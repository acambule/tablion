//! Dragging files inside the window: what is dragged ([`Payload`]), what is under the pointer
//! ([`offer`]), what the modifier keys ask for ([`Action`]) and what the drop was ([`Drop`]).
//!
//! Everything lives in the egui context, so widgets of different crates meet here without
//! knowing each other:
//!
//! 1. The widget a drag starts on calls [`begin`].
//! 2. Every widget that can take files calls [`offer`] while the pointer is over it.
//! 3. Once per frame, after all widgets are drawn, the application calls [`end_frame`]. It draws
//!    the hint at the pointer and, when the button is released over an offer, returns the [`Drop`].
//!
//! The crate changes no files and reads none: whether `Auto` moves or copies is settled with
//! the device numbers the widgets know ([`Action::settle`]) or, if they do not, by the
//! application.

mod hint;

use std::path::{Path, PathBuf};

use kit_app::egui::{Context, Id, Key, Modifiers, Pos2};

/// One dragged entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// Device and inode as the listing showed them.
    pub ident: Option<(u64, u64)>,
    pub is_dir: bool,
}

/// What is dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    pub items: Vec<Item>,
}

/// What to do with the dragged entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// No key held: move on the same device, else copy. Settled by [`Action::settle`].
    Auto,
    Copy,
    Move,
    Link,
}

impl Action {
    /// Alt links, Ctrl copies, Shift moves; Alt wins over Ctrl, Ctrl over Shift.
    pub fn from_modifiers(m: &Modifiers) -> Self {
        if m.alt {
            Self::Link
        } else if m.ctrl {
            Self::Copy
        } else if m.shift {
            Self::Move
        } else {
            Self::Auto
        }
    }

    /// `Auto` as it will be carried out, if the device of the target is known and every item's
    /// is known; otherwise it stays `Auto`. The other actions are returned as they are.
    pub fn settle(self, items: &[Item], target_device: Option<u64>) -> Self {
        if self != Self::Auto {
            return self;
        }
        let Some(dev) = target_device else {
            return self;
        };
        let mut devices = items.iter().map(|i| i.ident.map(|(d, _)| d));
        if devices.any(|d| d.is_none()) {
            return self;
        }
        if items.iter().all(|i| i.ident.map(|(d, _)| d) == Some(dev)) {
            Self::Move
        } else {
            Self::Copy
        }
    }
}

/// A place that takes files, as a widget offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub folder: PathBuf,
    /// The name shown in the hint.
    pub label: String,
    /// The device of the folder, if the widget knows it.
    pub device: Option<u64>,
}

/// A finished drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drop {
    pub items: Vec<Item>,
    pub folder: PathBuf,
    /// `Auto` if the widget did not know the device of the target.
    pub action: Action,
}

/// Files that another program drags over the window. The window system tells where the pointer
/// is and what will be done; nothing is known of the files before the drop.
#[derive(Clone, Copy)]
struct External {
    pos: Option<Pos2>,
    action: Action,
    /// Frames drawn since the drag came; the offers are only known after the first.
    frames: u32,
}

#[derive(Clone, Default)]
struct State {
    payload: Option<Payload>,
    external: Option<External>,
    /// The offer of this frame, and whether it takes the payload.
    offer: Option<(Offer, bool)>,
    /// The offer of the frame before, for an end that comes between frames.
    last_offer: Option<(Offer, bool)>,
}

fn id() -> Id {
    Id::new("kit_dnd_state")
}

fn load(ctx: &Context) -> State {
    ctx.data(|d| d.get_temp::<State>(id())).unwrap_or_default()
}

fn store(ctx: &Context, state: State) {
    ctx.data_mut(|d| d.insert_temp(id(), state));
}

/// Registers the texts of this crate. Call it once at start-up.
pub fn register_catalogs() {
    use kit_app::Language;
    kit_app::kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_app::kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

/// Starts a drag. Does nothing if one is going on, or there is nothing to drag.
pub fn begin(ctx: &Context, payload: Payload) {
    let mut state = load(ctx);
    if state.payload.is_some() || payload.items.is_empty() {
        return;
    }
    state.payload = Some(payload);
    state.offer = None;
    store(ctx, state);
    ctx.request_repaint();
}

/// Whether files are being dragged, by this program or another one.
pub fn is_active(ctx: &Context) -> bool {
    let state = load(ctx);
    state.payload.is_some() || state.external.is_some()
}

/// Where the pointer is for the widgets that take a drop: the position the window system
/// reports during a drag from another program, else the one of the mouse.
pub fn pointer(ctx: &Context) -> Option<Pos2> {
    match load(ctx).external {
        Some(external) => external.pos,
        None => ctx.input(|i| i.pointer.interact_pos()),
    }
}

/// Files from another program are over the window at `pos` (points of the window). `action` is
/// what the window system will do: `Copy` or `Move`. Call it with every report; the first starts
/// the drag.
pub fn set_external(ctx: &Context, pos: Pos2, action: Action) {
    let mut state = load(ctx);
    if state.payload.is_some() {
        return;
    }
    let frames = state.external.map_or(0, |e| e.frames);
    state.external = Some(External {
        pos: Some(pos),
        action,
        frames,
    });
    store(ctx, state);
    ctx.request_repaint();
}

/// The drag from another program is over (it left, or was dropped). Returns the place it was
/// over in the last frame and whether that place takes files; `None` if it was over nothing.
pub fn end_external(ctx: &Context) -> Option<(Offer, bool)> {
    let mut state = load(ctx);
    state.external.take()?;
    let offer = state.last_offer.take();
    state.offer = None;
    store(ctx, state);
    ctx.request_repaint();
    offer
}

/// Whether a drop from another program would be taken where it is now (as of the last frame);
/// `None` while no frame has been drawn since the drag came.
pub fn external_accepted(ctx: &Context) -> Option<bool> {
    let state = load(ctx);
    state.external.filter(|e| e.frames > 0)?;
    Some(state.last_offer.is_some_and(|(_, ok)| ok))
}

/// If files of this program are dragged and the pointer has left the window: ends the drag and
/// returns what was dragged, to be handed to the window system, which carries it on to other
/// programs.
pub fn leaving(ctx: &Context) -> Option<Payload> {
    let state = load(ctx);
    let payload = state.payload.clone()?;
    let pos = ctx.input(|i| i.pointer.interact_pos());
    // Under the grab of a pressed button the pointer goes on reporting positions outside the
    // window; a pointer that is gone altogether has left as well.
    let outside = match pos {
        None => true,
        Some(p) => !ctx.content_rect().contains(p) && ctx.input(|i| i.pointer.any_down()),
    };
    if !outside {
        return None;
    }
    cancel(ctx);
    Some(payload)
}

/// What is being dragged.
pub fn payload(ctx: &Context) -> Option<Payload> {
    load(ctx).payload
}

/// Whether the items may go into `folder` with this action: not a folder into itself or below,
/// and, unless copying or linking, not where all of them already are.
pub fn accepts(items: &[Item], folder: &Path, action: Action) -> bool {
    if items.is_empty() {
        return false;
    }
    if items.iter().any(|i| folder.starts_with(&i.path)) {
        return false;
    }
    match action {
        Action::Copy | Action::Link => true,
        Action::Auto | Action::Move => !items.iter().all(|i| i.path.parent() == Some(folder)),
    }
}

/// Called by a widget while the pointer is over it. Returns whether a drop here would be taken
/// (the widget can show it); the last offer of a frame is the one that counts.
pub fn offer(ctx: &Context, offer: Offer) -> bool {
    let mut state = load(ctx);
    let ok = if state.external.is_some() {
        // Nothing is known of the files, and they are copied or moved from elsewhere.
        true
    } else if let Some(payload) = &state.payload {
        let action = Action::from_modifiers(&ctx.input(|i| i.modifiers));
        accepts(&payload.items, &offer.folder, action)
    } else {
        return false;
    };
    state.offer = Some((offer, ok));
    store(ctx, state);
    ok
}

/// Ends the drag without a drop.
pub fn cancel(ctx: &Context) {
    store(ctx, State::default());
}

/// Once per frame, after everything is drawn: shows the hint, and returns the drop when the
/// button was released over a place that takes it. Escape cancels.
pub fn end_frame(ctx: &Context) -> Option<Drop> {
    let state = load(ctx);
    if let Some(external) = state.external {
        hint::paint_external(ctx, state.offer.as_ref(), external.pos, external.action);
        store(
            ctx,
            State {
                last_offer: state.offer,
                offer: None,
                external: Some(External {
                    frames: external.frames.saturating_add(1),
                    ..external
                }),
                ..state
            },
        );
        ctx.request_repaint();
        return None;
    }
    let payload = state.payload.clone()?;
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        cancel(ctx);
        return None;
    }
    let action = Action::from_modifiers(&ctx.input(|i| i.modifiers));
    if !ctx.input(|i| i.pointer.any_down()) {
        cancel(ctx);
        return match state.offer {
            Some((offer, true)) => Some(Drop {
                action: action.settle(&payload.items, offer.device),
                items: payload.items,
                folder: offer.folder,
            }),
            _ => None,
        };
    }
    hint::paint(ctx, &payload, state.offer.as_ref(), action);
    // The offers are made again with every frame.
    store(
        ctx,
        State {
            payload: Some(payload),
            offer: None,
            ..State::default()
        },
    );
    ctx.request_repaint();
    None
}

#[cfg(test)]
mod tests;
