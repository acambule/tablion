//! The clipboard on the Wayland connection of the window.
//!
//! winit keeps owning the connection. This module adds its own event queue, data device and
//! keyboard and reads them on a thread of its own. A request from another thread (offer,
//! clear) goes to that thread through a channel and an eventfd, so that the serial of the latest
//! key press is known when it is made (the compositor accepts a clipboard only with it).

use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use wayland_client::backend::Backend;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager;
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};

use crate::formats::{self, FileList};
use crate::{Error, Event, Wake};

/// The key code (evdev) of the V key. Positions on the keyboard, not letters: another layout
/// that moves the key is not followed.
const KEY_V: u32 = 47;
/// The bit of the Ctrl key in the modifiers of a standard keyboard.
const CTRL: u32 = 4;

type Payload = Arc<Vec<(String, Vec<u8>)>>;

struct Own {
    generation: u64,
    list: FileList,
}

/// What the thread of the connection and the callers share.
struct Shared {
    /// The serial of the latest input of the window.
    serial: AtomicU32,
    /// What another program (or we) put in the clipboard, with the formats it lists.
    offer: Mutex<Option<(WlDataOffer, Vec<String>)>>,
    own: Mutex<Option<Own>>,
    generation: AtomicU64,
    events: Mutex<Vec<Event>>,
    wake: Wake,
}

impl Shared {
    fn push(&self, event: Event) {
        if let Ok(mut events) = self.events.lock() {
            events.push(event);
        }
        (self.wake)();
    }
}

enum Command {
    Set { payload: Payload, generation: u64 },
    Clear,
}

/// The data of an offer: the formats it lists.
#[derive(Default)]
struct OfferData {
    mimes: Mutex<Vec<String>>,
}

struct Source {
    payload: Payload,
    generation: u64,
}

struct State {
    shared: Arc<Shared>,
    seat: WlSeat,
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    selection: Option<WlDataOffer>,
    ctrl: bool,
}

pub struct Wayland {
    conn: Connection,
    shared: Arc<Shared>,
    commands: Mutex<Sender<Command>>,
    wake_fd: Arc<OwnedFd>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Wayland {
    /// # Safety
    /// `display` must be the live `wl_display` of the window, and [`Wayland::shutdown`] must run
    /// before the display is closed.
    pub unsafe fn new(display: *mut c_void, wake: Wake) -> Result<Self, Error> {
        // SAFETY: guaranteed by the caller.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut events) = registry_queue_init::<State>(&conn)
            .map_err(|e| Error::Connect(format!("registry: {e}")))?;
        let qh = events.handle();
        let seat: WlSeat = globals
            .bind(&qh, 1..=5, ())
            .map_err(|e| Error::Connect(format!("wl_seat: {e}")))?;
        let manager: WlDataDeviceManager = globals
            .bind(&qh, 1..=3, ())
            .map_err(|e| Error::Connect(format!("wl_data_device_manager: {e}")))?;
        let device = manager.get_data_device(&seat, &qh, ());

        let shared = Arc::new(Shared {
            serial: AtomicU32::new(0),
            offer: Mutex::new(None),
            own: Mutex::new(None),
            generation: AtomicU64::new(0),
            events: Mutex::new(Vec::new()),
            wake,
        });
        let mut state = State {
            shared: shared.clone(),
            seat,
            keyboard: None,
            pointer: None,
            selection: None,
            ctrl: false,
        };
        events
            .roundtrip(&mut state)
            .map_err(|e| Error::Connect(format!("roundtrip: {e}")))?;
        publish(&state);

        let wake_fd = Arc::new(
            eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
                .map_err(|e| Error::Connect(format!("eventfd: {e}")))?,
        );
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            conn: conn.clone(),
            events,
            state,
            manager,
            device,
            commands: rx,
            wake_fd: wake_fd.clone(),
            stop: stop.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || worker.run())
            .map_err(|e| Error::Connect(format!("thread: {e}")))?;
        Ok(Self {
            conn,
            shared,
            commands: Mutex::new(tx),
            wake_fd,
            stop,
            thread: Mutex::new(Some(thread)),
        })
    }

    fn alive(&self) -> Result<(), Error> {
        if self.stop.load(Ordering::Relaxed) {
            Err(Error::Gone)
        } else {
            Ok(())
        }
    }

    fn send(&self, command: Command) -> Result<(), Error> {
        self.alive()?;
        self.commands
            .lock()
            .map_err(|_| Error::Gone)?
            .send(command)
            .map_err(|_| Error::Gone)?;
        // Wakes the thread: the number is added to the counter, any number will do.
        let _ = rustix::io::write(&*self.wake_fd, &1u64.to_ne_bytes());
        Ok(())
    }

    pub fn offer(&self, list: FileList) -> Result<(), Error> {
        self.alive()?;
        if self.shared.serial.load(Ordering::Relaxed) == 0 {
            return Err(Error::NoInput);
        }
        let payload: Payload = Arc::new(formats::payload(&list));
        let generation = self.shared.generation.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(mut own) = self.shared.own.lock() {
            *own = Some(Own { generation, list });
        }
        self.send(Command::Set {
            payload,
            generation,
        })
    }

    pub fn clear(&self) {
        let ours = self
            .shared
            .own
            .lock()
            .ok()
            .is_some_and(|mut own| own.take().is_some());
        if ours {
            let _ = self.send(Command::Clear);
        }
    }

    pub fn own(&self) -> Option<FileList> {
        self.shared
            .own
            .lock()
            .ok()
            .and_then(|own| own.as_ref().map(|o| o.list.clone()))
    }

    pub fn has_files(&self) -> bool {
        if self.own().is_some() {
            return true;
        }
        self.shared
            .offer
            .lock()
            .ok()
            .and_then(|o| o.as_ref().map(|(_, mimes)| formats::offers_files(mimes)))
            .unwrap_or(false)
    }

    pub fn read(&self, timeout: Duration) -> Result<Option<FileList>, Error> {
        self.alive()?;
        if let Some(list) = self.own() {
            return Ok(Some(list));
        }
        let current = self.shared.offer.lock().ok().and_then(|o| o.clone());
        let Some((offer, mimes)) = current else {
            return Ok(None);
        };
        let wanted = formats::wanted(&mimes);
        if wanted.is_empty() {
            return Ok(None);
        }
        let deadline = Instant::now() + timeout;
        let mut readers = Vec::new();
        let mut writers = Vec::new();
        for mime in wanted {
            let (reader, writer) = std::io::pipe().map_err(|e| Error::Io(e.to_string()))?;
            offer.receive(mime.clone(), writer.as_fd());
            readers.push((mime, reader));
            writers.push(writer);
        }
        // The requests must be on their way before our ends of the pipes are closed: the other
        // program sees the end of the data when its end is closed, and only then.
        self.conn.flush().map_err(|e| Error::Io(e.to_string()))?;
        drop(writers);
        let mut parts = Vec::new();
        for (mime, reader) in readers {
            parts.push((mime, read_until(reader, deadline)?));
        }
        formats::parse(&parts).map_err(|_| Error::TooMany)
    }

    pub fn poll(&self) -> Vec<Event> {
        self.shared
            .events
            .lock()
            .map(|mut e| std::mem::take(&mut *e))
            .unwrap_or_default()
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = rustix::io::write(&*self.wake_fd, &1u64.to_ne_bytes());
        let thread = self.thread.lock().ok().and_then(|mut t| t.take());
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

impl Drop for Wayland {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Reads a pipe to its end, but not longer than the deadline and not more than the limit.
fn read_until(mut reader: std::io::PipeReader, deadline: Instant) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let wait = Timespec {
            tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: i64::from(left.subsec_nanos()),
        };
        let mut fds = [PollFd::from_borrowed_fd(reader.as_fd(), PollFlags::IN)];
        match poll(&mut fds, Some(&wait)) {
            Ok(0) => return Err(Error::Timeout),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(Error::Io(e.to_string())),
        }
        // Readable (or closed): this read does not block.
        let n = reader
            .read(&mut chunk)
            .map_err(|e| Error::Io(e.to_string()))?;
        if n == 0 {
            return Ok(data);
        }
        data.extend_from_slice(chunk.get(..n).unwrap_or(&[]));
        if data.len() > formats::MAX_BYTES {
            return Err(Error::TooLarge);
        }
    }
}

fn mimes_of(offer: &WlDataOffer) -> Vec<String> {
    offer
        .data::<OfferData>()
        .and_then(|d| d.mimes.lock().ok().map(|m| m.clone()))
        .unwrap_or_default()
}

fn publish(state: &State) {
    let current = state
        .selection
        .as_ref()
        .map(|offer| (offer.clone(), mimes_of(offer)));
    if let Ok(mut slot) = state.shared.offer.lock() {
        *slot = current;
    }
}

/// Everything the thread of the connection owns.
struct Worker {
    conn: Connection,
    events: EventQueue<State>,
    state: State,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    commands: Receiver<Command>,
    wake_fd: Arc<OwnedFd>,
    stop: Arc<AtomicBool>,
}

impl Worker {
    fn run(mut self) {
        let qh = self.events.handle();
        while !self.stop.load(Ordering::Relaxed) {
            if self.events.dispatch_pending(&mut self.state).is_err() {
                break;
            }
            publish(&self.state);
            let _ = self.conn.flush();
            let Some(guard) = self.events.prepare_read() else {
                continue;
            };
            let (connection_ready, woken) = {
                let mut fds = [
                    PollFd::from_borrowed_fd(guard.connection_fd(), PollFlags::IN),
                    PollFd::from_borrowed_fd(self.wake_fd.as_fd(), PollFlags::IN),
                ];
                // The wake-up ends the wait at once; the limit only guards against a lost one.
                let wait = Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };
                match poll(&mut fds, Some(&wait)) {
                    Ok(_) => (
                        fds.first()
                            .is_some_and(|f| f.revents().contains(PollFlags::IN)),
                        fds.get(1)
                            .is_some_and(|f| f.revents().contains(PollFlags::IN)),
                    ),
                    Err(_) => (false, false),
                }
            };
            if connection_ready {
                // Another reader (winit) may have been faster; that is not an error.
                let _ = guard.read();
            } else {
                drop(guard);
            }
            if woken {
                let mut counter = [0u8; 8];
                let _ = rustix::io::read(&*self.wake_fd, &mut counter);
                self.take_in_input();
                while let Ok(command) = self.commands.try_recv() {
                    self.apply(command, &qh);
                }
            }
        }
    }

    /// Reads what is waiting on the connection, so that the serial of a key that was pressed
    /// just now is known.
    fn take_in_input(&mut self) {
        let _ = self.events.dispatch_pending(&mut self.state);
        if let Some(guard) = self.events.prepare_read() {
            let now = Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            let mut fds = [PollFd::from_borrowed_fd(
                guard.connection_fd(),
                PollFlags::IN,
            )];
            if poll(&mut fds, Some(&now)).is_ok_and(|n| n > 0) {
                let _ = guard.read();
            } else {
                drop(guard);
            }
        }
        let _ = self.events.dispatch_pending(&mut self.state);
    }

    fn apply(&mut self, command: Command, qh: &QueueHandle<State>) {
        let serial = self.state.shared.serial.load(Ordering::Relaxed);
        match command {
            Command::Set {
                payload,
                generation,
            } => {
                let source = self.manager.create_data_source(
                    qh,
                    Source {
                        payload: payload.clone(),
                        generation,
                    },
                );
                for (mime, _) in payload.iter() {
                    source.offer(mime.clone());
                }
                self.device.set_selection(Some(&source), serial);
            }
            Command::Clear => self.device.set_selection(None, serial),
        }
        let _ = self.conn.flush();
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut state.selection, id) {
                    old.destroy();
                }
                publish(state);
            }
            // Dragging is not ours: the offer of a drag is dropped unanswered.
            wl_data_device::Event::Enter {
                id: Some(offer), ..
            } => offer.destroy(),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, OfferData::default()),
    ]);
}

impl Dispatch<WlDataOffer, OfferData> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &OfferData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event
            && let Ok(mut mimes) = data.mimes.lock()
        {
            mimes.push(mime_type);
        }
    }
}

impl Dispatch<WlDataSource, Source> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        data: &Source,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let payload = data.payload.clone();
                // Another program reads at its own pace: a thread per request, so that the
                // connection goes on.
                let _ = std::thread::Builder::new()
                    .name("clipboard-send".into())
                    .spawn(move || {
                        if let Some((_, bytes)) = payload.iter().find(|(m, _)| *m == mime_type) {
                            let _ = std::fs::File::from(fd).write_all(bytes);
                        }
                    });
            }
            wl_data_source::Event::Cancelled => {
                source.destroy();
                // An old source is cancelled when a newer one of ours replaces it: only the
                // current one means that another program took the clipboard.
                let lost = state.shared.own.lock().ok().is_some_and(|mut own| {
                    let current = own
                        .as_ref()
                        .is_some_and(|o| o.generation == data.generation);
                    if current {
                        *own = None;
                    }
                    current
                });
                if lost {
                    state.shared.push(Event::Lost);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if caps.contains(Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
        let _ = &state.seat;
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            state.shared.serial.store(serial, Ordering::Relaxed);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { serial, .. } => {
                state.shared.serial.store(serial, Ordering::Relaxed);
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                state.shared.serial.store(serial, Ordering::Relaxed);
                if state.ctrl && key == KEY_V {
                    state.shared.push(Event::PasteKey);
                }
            }
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                state.ctrl = mods_depressed & CTRL != 0;
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore WlDataDeviceManager);
