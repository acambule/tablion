//! Own Wayland objects on the connection of the window: drag and drop in both directions,
//! the clipboard and window activation.
//!
//! winit keeps owning the connection. This module adds its own event queue, data device,
//! pointer and keyboard and reads them on a thread of its own.

use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

use crate::shared::{Shared, Update};

/// Formats whose content is read and logged when something is received.
const INTERESTING: &[&str] = &[
    "text/uri-list",
    "x-special/gnome-copied-files",
    "application/x-kde-cutselection",
    "application/x-kde4-urilist",
    "application/vnd.portal.filetransfer",
    "text/plain;charset=utf-8",
];

/// The most that is read from another program for one format.
const LIMIT: u64 = 64 * 1024;

/// What this program offers to others: one entry per format.
pub type Payload = Arc<Vec<(String, Vec<u8>)>>;

#[derive(Clone, Copy)]
enum Role {
    Drag,
    Clipboard,
}

struct Source {
    payload: Payload,
    role: Role,
}

#[derive(Default)]
struct Offer {
    mimes: Mutex<Vec<String>>,
}

struct Incoming {
    offer: WlDataOffer,
    mimes: Vec<String>,
}

struct State {
    shared: Shared,
    surface: WlSurface,
    drag: Option<Incoming>,
    clipboard: Option<WlDataOffer>,
    /// The action the compositor chose for the current drag.
    action: DndAction,
}

pub struct Wayland {
    conn: Connection,
    queue: QueueHandle<State>,
    shared: Shared,
    surface: WlSurface,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    activation: Option<XdgActivationV1>,
    clipboard: Arc<Mutex<Option<(WlDataOffer, Vec<String>)>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Wayland {
    /// # Safety
    /// `display` and `surface` must be the live `wl_display` and `wl_surface` of the window,
    /// and [`Wayland::shutdown`] must run before the window is destroyed.
    pub unsafe fn new(
        display: *mut c_void,
        surface: *mut c_void,
        shared: Shared,
    ) -> Result<Self, String> {
        // SAFETY: guaranteed by the caller.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        // SAFETY: guaranteed by the caller; the interface matches the pointer.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }
            .map_err(|e| format!("surface id: {e}"))?;
        let surface = WlSurface::from_id(&conn, id).map_err(|e| format!("surface: {e}"))?;

        let (globals, mut events) =
            registry_queue_init::<State>(&conn).map_err(|e| format!("registry: {e}"))?;
        let queue = events.handle();
        let seat: WlSeat = globals
            .bind(&queue, 1..=5, ())
            .map_err(|e| format!("wl_seat: {e}"))?;
        let manager: WlDataDeviceManager = globals
            .bind(&queue, 3..=3, ())
            .map_err(|e| format!("wl_data_device_manager 3: {e}"))?;
        let activation: Option<XdgActivationV1> = globals.bind(&queue, 1..=1, ()).ok();
        let device = manager.get_data_device(&seat, &queue, ());
        let _pointer = seat.get_pointer(&queue, ());
        let _keyboard = seat.get_keyboard(&queue, ());

        let clipboard = Arc::new(Mutex::new(None));
        let mut state = State {
            shared: shared.clone(),
            surface: surface.clone(),
            drag: None,
            clipboard: None,
            action: DndAction::None,
        };
        events
            .roundtrip(&mut state)
            .map_err(|e| format!("roundtrip: {e}"))?;
        publish_clipboard(&state, &clipboard);

        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (stop, conn, clipboard) = (stop.clone(), conn.clone(), clipboard.clone());
            std::thread::spawn(move || read_events(conn, events, state, clipboard, stop))
        };
        shared.log(format!(
            "Wayland: eigene Anbindung aktiv (xdg_activation: {})",
            activation.is_some()
        ));
        Ok(Self {
            conn,
            queue,
            shared,
            surface,
            manager,
            device,
            activation,
            clipboard,
            stop,
            thread: Some(thread),
        })
    }

    fn source(&self, payload: Payload, role: Role) -> WlDataSource {
        let mimes: Vec<String> = payload.iter().map(|(mime, _)| mime.clone()).collect();
        let source = self
            .manager
            .create_data_source(&self.queue, Source { payload, role });
        for mime in mimes {
            source.offer(mime);
        }
        source
    }

    /// Hands the running mouse drag over to the compositor. Needs the button still pressed.
    pub fn start_drag(&self, payload: Payload) {
        let Some(serial) = self.shared.read(|s| s.button_serial) else {
            self.shared
                .log("Ziehen: keine Seriennummer eines Tastendrucks");
            return;
        };
        let source = self.source(payload, Role::Drag);
        source.set_actions(DndAction::Copy | DndAction::Move);
        self.device
            .start_drag(Some(&source), &self.surface, None, serial);
        self.shared
            .log(format!("Ziehen gestartet (serial {serial})"));
        self.flush();
    }

    pub fn set_clipboard(&self, payload: Payload) {
        let Some(serial) = self.shared.read(|s| s.input_serial) else {
            self.shared
                .log("Zwischenablage: keine Seriennummer einer Eingabe");
            return;
        };
        let source = self.source(payload, Role::Clipboard);
        self.device.set_selection(Some(&source), serial);
        self.shared
            .log(format!("Zwischenablage gesetzt (serial {serial})"));
        self.flush();
    }

    pub fn read_clipboard(&self) {
        let current = self.clipboard.lock().ok().and_then(|c| c.clone());
        let Some((offer, mimes)) = current else {
            self.shared
                .log("Zwischenablage ist leer oder nicht sichtbar");
            return;
        };
        self.shared
            .log(format!("Zwischenablage, Formate: {}", mimes.join(", ")));
        let readers = request(&self.conn, &offer, &mimes);
        let shared = self.shared.clone();
        std::thread::spawn(move || report(&shared, "Zwischenablage", readers));
    }

    pub fn activate(&self, token: String) {
        match &self.activation {
            Some(activation) => {
                activation.activate(token, &self.surface);
                self.flush();
            }
            None => self.shared.log("xdg_activation fehlt"),
        }
    }

    fn flush(&self) {
        if let Err(error) = self.conn.flush() {
            self.shared.log(format!("flush: {error}"));
        }
    }

    /// Stops the reading thread. Must run while the window still exists.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Wayland {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn publish_clipboard(state: &State, out: &Mutex<Option<(WlDataOffer, Vec<String>)>>) {
    let current = state
        .clipboard
        .as_ref()
        .map(|offer| (offer.clone(), mimes_of(offer)));
    if let Ok(mut slot) = out.lock() {
        *slot = current;
    }
}

fn read_events(
    conn: Connection,
    mut events: EventQueue<State>,
    mut state: State,
    clipboard: Arc<Mutex<Option<(WlDataOffer, Vec<String>)>>>,
    stop: Arc<AtomicBool>,
) {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: 20_000_000,
    };
    while !stop.load(Ordering::Relaxed) {
        if let Err(error) = events.dispatch_pending(&mut state) {
            state.shared.log(format!("Wayland-Verteilung: {error}"));
            return;
        }
        publish_clipboard(&state, &clipboard);
        let _ = conn.flush();
        let Some(guard) = events.prepare_read() else {
            continue;
        };
        let readable = {
            let mut fds = [PollFd::from_borrowed_fd(
                guard.connection_fd(),
                PollFlags::IN,
            )];
            poll(&mut fds, Some(&wait)).is_ok_and(|n| n > 0)
        };
        if readable {
            // Another reader (winit) may have been faster; that is not an error.
            let _ = guard.read();
        }
    }
}

fn mimes_of(offer: &WlDataOffer) -> Vec<String> {
    offer
        .data::<Offer>()
        .and_then(|data| data.mimes.lock().ok().map(|m| m.clone()))
        .unwrap_or_default()
}

/// Asks the other program for the interesting formats. The answers arrive through pipes.
fn request(
    conn: &Connection,
    offer: &WlDataOffer,
    mimes: &[String],
) -> Vec<(String, std::io::PipeReader)> {
    let mut readers = Vec::new();
    for mime in mimes.iter().filter(|m| INTERESTING.contains(&m.as_str())) {
        let Ok((reader, writer)) = std::io::pipe() else {
            continue;
        };
        offer.receive(mime.clone(), writer.as_fd());
        // The request must be on its way before our end of the pipe is closed.
        let _ = conn.flush();
        readers.push((mime.clone(), reader));
    }
    readers
}

/// Reads the answers. Runs on its own thread: the other side may be slow or ourselves.
fn report(shared: &Shared, what: &str, readers: Vec<(String, std::io::PipeReader)>) {
    for (mime, reader) in readers {
        let mut bytes = Vec::new();
        match reader.take(LIMIT).read_to_end(&mut bytes) {
            Ok(_) => {
                shared.log(format!(
                    "{what} [{mime}] {} Bytes: {:?}",
                    bytes.len(),
                    String::from_utf8_lossy(&bytes)
                ));
                if mime == "text/uri-list" {
                    for line in String::from_utf8_lossy(&bytes).lines() {
                        if let Some(path) = crate::uri::from_uri(line) {
                            let kind = std::fs::symlink_metadata(&path).map(|m| m.file_type());
                            shared.log(format!(
                                "  Pfad {path:?} (Link: {:?})",
                                kind.map(|k| k.is_symlink()).ok()
                            ));
                        }
                    }
                }
            }
            Err(error) => shared.log(format!("{what} [{mime}] Fehler: {error}")),
        }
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
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id,
            } => {
                let Some(offer) = id else { return };
                if surface != state.surface {
                    offer.destroy();
                    return;
                }
                let mimes = mimes_of(&offer);
                state.shared.log(format!(
                    "Ziehen betritt Fenster, Formate: {}",
                    mimes.join(", ")
                ));
                let files = mimes.iter().any(|m| m == "text/uri-list");
                offer.accept(serial, files.then(|| "text/uri-list".to_owned()));
                if files {
                    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                } else {
                    offer.set_actions(DndAction::None, DndAction::None);
                }
                state.action = DndAction::None;
                state.drag = Some(Incoming { offer, mimes });
                state
                    .shared
                    .update(Update::Hover(Some((x as f32, y as f32))));
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                state
                    .shared
                    .update(Update::Hover(Some((x as f32, y as f32))));
            }
            wl_data_device::Event::Leave => {
                if let Some(drag) = state.drag.take() {
                    drag.offer.destroy();
                    state.shared.log("Ziehen verlässt Fenster");
                }
                state.shared.update(Update::Hover(None));
            }
            wl_data_device::Event::Drop => {
                let Some(drag) = state.drag.take() else {
                    return;
                };
                let action = state.action;
                state.shared.update(Update::Drop(format!("{action:?}")));
                let readers = request(conn, &drag.offer, &drag.mimes);
                let (shared, conn) = (state.shared.clone(), conn.clone());
                std::thread::spawn(move || {
                    report(&shared, "Ablage", readers);
                    // Nothing is copied or moved here. Only a copy is reported as finished:
                    // after a finished move the other program might delete its files.
                    if action == DndAction::Copy {
                        drag.offer.finish();
                    }
                    drag.offer.destroy();
                    let _ = conn.flush();
                });
            }
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut state.clipboard, id) {
                    old.destroy();
                }
                let mimes = state.clipboard.as_ref().map(mimes_of).unwrap_or_default();
                state
                    .shared
                    .log(format!("Zwischenablage geändert: {}", mimes.join(", ")));
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offer::default()),
    ]);
}

impl Dispatch<WlDataOffer, Offer> for State {
    fn event(
        state: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &Offer,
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
            } => {
                if action != state.action {
                    state.action = action;
                    state
                        .shared
                        .log(format!("Aktion vom Compositor: {action:?}"));
                }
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
                state
                    .shared
                    .log(format!("Anderes Programm liest [{mime_type}]"));
                send(&state.shared, &data.payload, &mime_type, fd);
            }
            wl_data_source::Event::Cancelled => {
                source.destroy();
                match data.role {
                    Role::Drag => {
                        state.shared.log("Eigenes Ziehen abgebrochen");
                        state.shared.update(Update::DragOver);
                    }
                    Role::Clipboard => state.shared.log("Zwischenablage von anderem übernommen"),
                }
            }
            wl_data_source::Event::DndDropPerformed => {
                state.shared.log("Eigenes Ziehen: abgelegt");
                state.shared.update(Update::DragOver);
            }
            wl_data_source::Event::DndFinished => {
                state.shared.log("Eigenes Ziehen: Ziel ist fertig");
                source.destroy();
                state.shared.update(Update::DragOver);
            }
            wl_data_source::Event::Action {
                dnd_action: WEnum::Value(action),
            } => state
                .shared
                .log(format!("Eigenes Ziehen, Aktion: {action:?}")),
            _ => {}
        }
    }
}

fn send(shared: &Shared, payload: &Payload, mime: &str, fd: OwnedFd) {
    let (payload, mime, shared) = (payload.clone(), mime.to_owned(), shared.clone());
    std::thread::spawn(move || {
        if let Some((_, bytes)) = payload.iter().find(|(m, _)| *m == mime)
            && let Err(error) = std::fs::File::from(fd).write_all(bytes)
        {
            shared.log(format!("Senden [{mime}]: {error}"));
        }
    });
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
            state.shared.update(Update::Button(serial));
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
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => state.shared.update(Update::Key(serial, key)),
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                state.shared.update(Update::Modifiers(mods_depressed));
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

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlDataDeviceManager);
delegate_noop!(State: ignore XdgActivationV1);
