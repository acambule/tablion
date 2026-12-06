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
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};

use crate::formats::{self, FileList};
use crate::{DragAction, DropContent, Error, Event, Wake};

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
    /// The serial of the latest press of a pointer button: a drag needs that one.
    button_serial: AtomicU32,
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
    Drag { payload: Payload },
    Accept(bool),
}

/// What a source is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Clipboard,
    Drag,
}

/// The ARK formats of a drag out of an archive.
const ARK_SERVICE: &str = "application/x-kde-ark-dndextract-service";
const ARK_PATH: &str = "application/x-kde-ark-dndextract-path";

/// A drag from another program that is over the window.
struct Incoming {
    offer: WlDataOffer,
    mimes: Vec<String>,
    serial: u32,
    /// The format to accept it with.
    accept: String,
}

fn accepted_format(mimes: &[String]) -> Option<String> {
    if formats::offers_files(mimes) {
        Some(formats::URI_LIST.to_owned())
            .filter(|f| mimes.contains(f))
            .or_else(|| Some(formats::GNOME_FILES.to_owned()))
    } else if mimes.iter().any(|m| m == ARK_SERVICE) && mimes.iter().any(|m| m == ARK_PATH) {
        Some(ARK_SERVICE.to_owned())
    } else {
        None
    }
}

fn drag_action(action: DndAction) -> DragAction {
    if action == DndAction::Move {
        DragAction::Move
    } else {
        DragAction::Copy
    }
}

/// The data of an offer: the formats it lists.
#[derive(Default)]
struct OfferData {
    mimes: Mutex<Vec<String>>,
}

struct Source {
    payload: Payload,
    generation: u64,
    role: Role,
}

struct State {
    shared: Arc<Shared>,
    seat: WlSeat,
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    selection: Option<WlDataOffer>,
    ctrl: bool,
    /// The surface of the window; drags concern only this one.
    surface: Option<WlSurface>,
    drag: Option<Incoming>,
    /// What the compositor chose for the drag over the window, and where it is.
    action: DndAction,
    position: (f32, f32),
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
    pub unsafe fn new(
        display: *mut c_void,
        surface: Option<*mut c_void>,
        wake: Wake,
    ) -> Result<Self, Error> {
        // SAFETY: guaranteed by the caller.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let surface = match surface {
            // SAFETY: guaranteed by the caller; the interface matches the pointer.
            Some(ptr) => Some(
                unsafe { ObjectId::from_ptr(WlSurface::interface(), ptr.cast()) }
                    .map_err(|e| Error::Connect(format!("surface id: {e}")))
                    .and_then(|id| {
                        WlSurface::from_id(&conn, id)
                            .map_err(|e| Error::Connect(format!("surface: {e}")))
                    })?,
            ),
            None => None,
        };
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
            button_serial: AtomicU32::new(0),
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
            surface,
            drag: None,
            action: DndAction::None,
            position: (0.0, 0.0),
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

    pub fn start_drag(&self, list: FileList) -> Result<(), Error> {
        self.alive()?;
        if self.shared.button_serial.load(Ordering::Relaxed) == 0 {
            return Err(Error::NoInput);
        }
        let payload: Payload = Arc::new(formats::payload(&list));
        self.send(Command::Drag { payload })
    }

    pub fn accept_drop(&self, accept: bool) {
        let _ = self.send(Command::Accept(accept));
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

/// What the program may do with the files: with `on` copy or move, else nothing.
fn set_actions(offer: &WlDataOffer, on: bool) {
    if offer.version() < 3 {
        return;
    }
    if on {
        offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
    } else {
        offer.set_actions(DndAction::None, DndAction::None);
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

    fn start_drag(&mut self, payload: Payload, qh: &QueueHandle<State>) {
        let serial = self.state.shared.button_serial.load(Ordering::Relaxed);
        let Some(surface) = self.state.surface.clone().filter(|_| serial != 0) else {
            self.state.shared.push(Event::DragEnded);
            return;
        };
        let source = self.manager.create_data_source(
            qh,
            Source {
                payload: payload.clone(),
                generation: 0,
                role: Role::Drag,
            },
        );
        for (mime, _) in payload.iter() {
            source.offer(mime.clone());
        }
        if source.version() >= 3 {
            source.set_actions(DndAction::Copy | DndAction::Move);
        }
        self.device
            .start_drag(Some(&source), &surface, None, serial);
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
                        role: Role::Clipboard,
                    },
                );
                for (mime, _) in payload.iter() {
                    source.offer(mime.clone());
                }
                self.device.set_selection(Some(&source), serial);
            }
            Command::Clear => self.device.set_selection(None, serial),
            Command::Drag { payload } => self.start_drag(payload, qh),
            Command::Accept(accept) => {
                if let Some(drag) = &self.state.drag {
                    if accept {
                        drag.offer.accept(drag.serial, Some(drag.accept.clone()));
                        set_actions(&drag.offer, true);
                    } else {
                        drag.offer.accept(drag.serial, None);
                        set_actions(&drag.offer, false);
                    }
                }
            }
        }
        let _ = self.conn.flush();
    }
}

impl State {
    fn push_over(&self) {
        if self.drag.is_some() {
            self.shared.push(Event::DragOver {
                x: self.position.0,
                y: self.position.1,
                action: drag_action(self.action),
            });
        }
    }
}

/// Reads what was dropped, on a thread of its own (the other program may be slow), and reports
/// it. A copy is reported as finished to the source; after a move it is not: the source might
/// delete its files, and it is the application that moves them.
fn take_drop(conn: &Connection, shared: Arc<Shared>, drag: Incoming, action: DragAction) {
    let wanted: Vec<String> = if formats::offers_files(&drag.mimes) {
        formats::wanted(&drag.mimes)
    } else {
        vec![ARK_SERVICE.to_owned(), ARK_PATH.to_owned()]
    };
    let mut readers = Vec::new();
    for mime in wanted {
        let Ok((reader, writer)) = std::io::pipe() else {
            continue;
        };
        drag.offer.receive(mime.clone(), writer.as_fd());
        readers.push((mime, reader, writer));
    }
    // The requests must be on their way before our ends of the pipes are closed.
    let _ = conn.flush();
    let conn = conn.clone();
    let thread_shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("drop-read".into())
        .spawn(move || {
            let deadline = Instant::now() + DROP_WAIT;
            let mut parts = Vec::new();
            let mut failed = None;
            for (mime, reader, writer) in readers {
                drop(writer);
                match read_until(reader, deadline) {
                    Ok(bytes) => parts.push((mime, bytes)),
                    Err(e) => failed = Some(e),
                }
            }
            let content = match failed {
                Some(e) => Err(e),
                None => content_of(&drag.mimes, &parts),
            };
            if action == DragAction::Copy {
                drag.offer.finish();
            }
            drag.offer.destroy();
            let _ = conn.flush();
            thread_shared.push(Event::Dropped { content, action });
        });
    if spawned.is_err() {
        shared.push(Event::Dropped {
            content: Err(Error::Io("thread".into())),
            action,
        });
    }
}

/// How long a drop waits for the program that dragged.
const DROP_WAIT: Duration = Duration::from_secs(10);

fn content_of(mimes: &[String], parts: &[(String, Vec<u8>)]) -> Result<DropContent, Error> {
    if formats::offers_files(mimes) {
        return match formats::parse(parts).map_err(|_| Error::TooMany)? {
            Some(list) => Ok(DropContent::Files(list)),
            None => Err(Error::Io("no files".into())),
        };
    }
    let text = |mime: &str| {
        parts
            .iter()
            .find(|(m, _)| m == mime)
            .and_then(|(_, b)| String::from_utf8(b.clone()).ok())
            .map(|t| t.trim_end_matches('\0').trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    match (text(ARK_SERVICE), text(ARK_PATH)) {
        (Some(service), Some(path)) => Ok(DropContent::Ark { service, path }),
        _ => Err(Error::Io("no archive".into())),
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut state.selection, id) {
                    old.destroy();
                }
                publish(state);
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(offer),
            } => {
                let mimes = mimes_of(&offer);
                match accepted_format(&mimes) {
                    Some(accept) if state.surface.as_ref() == Some(&surface) => {
                        offer.accept(serial, Some(accept.clone()));
                        set_actions(&offer, true);
                        state.action = DndAction::None;
                        state.position = (x as f32, y as f32);
                        state.drag = Some(Incoming {
                            offer,
                            mimes,
                            serial,
                            accept,
                        });
                        state.push_over();
                    }
                    // Not for us, or nothing we can take: the other program shows that.
                    _ => {
                        offer.accept(serial, None);
                        offer.destroy();
                    }
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                state.position = (x as f32, y as f32);
                state.push_over();
            }
            wl_data_device::Event::Leave => {
                if let Some(drag) = state.drag.take() {
                    drag.offer.destroy();
                    state.shared.push(Event::DragLeave);
                }
            }
            wl_data_device::Event::Drop => {
                if let Some(drag) = state.drag.take() {
                    let action = drag_action(state.action);
                    take_drop(conn, state.shared.clone(), drag, action);
                }
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, OfferData::default()),
    ]);
}

impl Dispatch<WlDataOffer, OfferData> for State {
    fn event(
        state: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &OfferData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                if let Ok(mut mimes) = data.mimes.lock() {
                    mimes.push(mime_type);
                }
            }
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } if action != state.action => {
                state.action = action;
                state.push_over();
            }
            _ => {}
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
            wl_data_source::Event::DndDropPerformed => {
                if data.role == Role::Drag {
                    state.shared.push(Event::DragEnded);
                }
            }
            wl_data_source::Event::DndFinished => source.destroy(),
            wl_data_source::Event::Cancelled if data.role == Role::Drag => {
                source.destroy();
                state.shared.push(Event::DragEnded);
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
            state.shared.button_serial.store(serial, Ordering::Relaxed);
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
