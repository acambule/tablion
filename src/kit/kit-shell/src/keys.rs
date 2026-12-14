//! From key strokes to commands. The key bindings come from `kit-keymap`; this module reads the
//! strokes of a frame, finds the command for each in the current context and hands it on. Nothing
//! is run here: the commands go to the application.
//!
//! * A binding applies only where its condition holds (`"when": "panelFocus"`); the context is
//!   built by [`key_context`].
//! * Bindings of two strokes (`Ctrl+K Ctrl+S`) work through [`KeyDispatcher`], which remembers
//!   the first stroke. `Esc`, a mouse click or a stroke that completes nothing ends the sequence.
//! * A stroke that is used is taken out of the input of the frame, so that widgets do not see it
//!   again (as text, as clipboard action or as a shortcut of their own).
//! * Ctrl+C, X and V arrive from the window system as clipboard events without a key press.
//!   They count as the strokes, so that they can be bound like any other.
//! * Ctrl+Insert and Shift+Insert copy and paste in text fields, as Ctrl+C and Ctrl+V do.
//!   egui-winit knows them only on Windows.

use egui::{Event, Key, Modifiers, ViewportCommand};
use kit_keymap::{Chord, Context, Keymap};
use kit_layout::{Container, DockLayout};

/// What the dispatcher found in a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// A binding fired: run this command.
    Command(String),
    /// The first stroke of a sequence was pressed; the second one is awaited.
    Pending(Chord),
    /// The open sequence ended without a command (`Esc` or a mouse click).
    Cancelled,
    /// The two strokes are no sequence.
    Unbound { first: Chord, second: Chord },
}

/// The names that hold right now, for the conditions of the bindings.
///
/// * `documentFocus`: the focus is in the center, `panelFocus`: in a sidebar or the bottom area
///   (at most one of them, see [`kit_keymap::FOCUS_AREAS`]).
/// * `textInputFocus`: a text field has the keyboard, so that bindings like undo can leave the
///   keys to it (`"when": "!textInputFocus"`).
pub fn key_context(layout: &DockLayout, text_input: bool) -> Context {
    let mut ctx = Context::new();
    let area = layout
        .focused_group()
        .and_then(|g| layout.locate_group(g))
        .map(|c| match c {
            Container::Center => "documentFocus",
            _ => "panelFocus",
        });
    if let Some(area) = area {
        ctx = ctx.with(area);
    }
    if text_input {
        ctx = ctx.with("textInputFocus");
    }
    ctx
}

fn is_clipboard_chord(c: &Chord) -> bool {
    c.ctrl && !c.alt && !c.shift && matches!(c.key, Key::C | Key::X | Key::V)
}

/// What a key press asks of the text field that has the keyboard, if it is one of the Insert
/// strokes.
fn insert_clipboard(event: &Event) -> Option<ViewportCommand> {
    let Event::Key {
        key: Key::Insert,
        pressed: true,
        modifiers: m,
        ..
    } = event
    else {
        return None;
    };
    match (m.command || m.ctrl, m.shift, m.alt) {
        (true, false, false) => Some(ViewportCommand::RequestCopy),
        (false, true, false) => Some(ViewportCommand::RequestPaste),
        _ => None,
    }
}

/// Remembers the first stroke of a sequence between frames.
#[derive(Debug, Default)]
pub struct KeyDispatcher {
    pending: Option<Chord>,
}

impl KeyDispatcher {
    /// The first stroke of the open sequence, if there is one.
    pub fn pending(&self) -> Option<Chord> {
        self.pending
    }

    /// Ends an open sequence.
    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// Judges one stroke. `None` means it is not for the dispatcher and goes on to the widgets.
    pub fn step(&mut self, keymap: &Keymap, ctx: &Context, chord: Chord) -> Option<KeyEvent> {
        if let Some(first) = self.pending.take() {
            if chord.key == Key::Escape && !chord.ctrl && !chord.alt && !chord.shift {
                return Some(KeyEvent::Cancelled);
            }
            return Some(match keymap.lookup_pair(&first, &chord, ctx) {
                Some(binding) => KeyEvent::Command(binding.command.clone()),
                None => KeyEvent::Unbound {
                    first,
                    second: chord,
                },
            });
        }
        // A stroke that begins a sequence triggers nothing by itself.
        if keymap.starts_sequence(&chord, ctx) {
            self.pending = Some(chord);
            return Some(KeyEvent::Pending(chord));
        }
        keymap
            .lookup_in(&chord, ctx)
            .map(|b| KeyEvent::Command(b.command.clone()))
    }

    /// Reads the strokes of this frame, returns what they mean and takes the used ones out of the
    /// input. Call it at the start of a frame, before any widget is drawn.
    pub fn process(
        &mut self,
        egui_ctx: &egui::Context,
        keymap: &Keymap,
        ctx: &Context,
    ) -> Vec<KeyEvent> {
        let mut found = Vec::new();
        let typing = egui_ctx.text_edit_focused();
        let mut requests = Vec::new();
        egui_ctx.input_mut(|input| {
            if self.pending.is_some() && input.pointer.any_pressed() {
                self.cancel();
                found.push(KeyEvent::Cancelled);
            }
            let events = std::mem::take(&mut input.events);
            let mut kept = Vec::with_capacity(events.len());
            let mut used: Vec<Chord> = Vec::new();
            for event in events {
                if let Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = &event
                {
                    let chord = Chord::from_event(*key, *modifiers);
                    if let Some(result) = self.step(keymap, ctx, chord) {
                        used.push(chord);
                        found.push(result);
                        continue;
                    }
                }
                kept.push(event);
            }
            // egui-winit turns Ctrl+C, X and V into clipboard events and reports no key press
            // for them, so the bindings of these strokes are looked up here.
            let mut index = 0;
            while index < kept.len() {
                let key = match &kept[index] {
                    Event::Copy => Key::C,
                    Event::Cut => Key::X,
                    Event::Paste(_) => Key::V,
                    _ => {
                        index += 1;
                        continue;
                    }
                };
                let chord = Chord::from_event(key, Modifiers::COMMAND);
                // With a key press in the same frame the stroke was judged already.
                if !used.contains(&chord)
                    && let Some(result) = self.step(keymap, ctx, chord)
                {
                    used.push(chord);
                    found.push(result);
                    kept.remove(index);
                } else {
                    index += 1;
                }
            }
            // What accompanies a used stroke belongs to it: the typed character of a Ctrl or Alt
            // stroke, and the clipboard events that egui derives from Ctrl+C, X and V.
            let clipboard = used.iter().any(is_clipboard_chord);
            kept.retain(|e| match e {
                Event::Text(text) => !used
                    .iter()
                    .any(|c| (c.ctrl || c.alt) && Key::from_name(text) == Some(c.key)),
                Event::Copy | Event::Cut | Event::Paste(_) => !clipboard,
                _ => true,
            });
            // A binding has had its say; what is left of these strokes is for the text field.
            if typing {
                kept.retain(|e| match insert_clipboard(e) {
                    Some(request) => {
                        requests.push(request);
                        false
                    }
                    None => true,
                });
            }
            input.events = kept;
        });
        // The answer arrives as a copy or paste event of the next frame.
        for request in requests {
            egui_ctx.send_viewport_cmd(request);
            egui_ctx.request_repaint();
        }
        found
    }
}
