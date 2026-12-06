//! State that the Wayland threads and the window share, and the log.

use std::fs::File;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;

#[derive(Default)]
pub struct Data {
    pub lines: Vec<String>,
    /// Position of a drag over the window, in surface coordinates.
    pub hover: Option<(f32, f32)>,
    /// Position and action of a drop that the window has not shown yet.
    pub dropped: Option<((f32, f32), String)>,
    /// Our own drag has ended: the window must forget the pressed button.
    pub release_button: bool,
    pub button_serial: Option<u32>,
    pub input_serial: Option<u32>,
    pub modifiers: u32,
    /// Key codes pressed with Ctrl, seen on our own keyboard.
    pub ctrl_keys: Vec<u32>,
    pub activation: Option<String>,
}

pub enum Update {
    Hover(Option<(f32, f32)>),
    Drop(String),
    DragOver,
    Button(u32),
    Key(u32, u32),
    Modifiers(u32),
    Activation(String),
}

const CTRL: u32 = 4;

struct Inner {
    data: Mutex<(Data, Option<File>)>,
    ctx: egui::Context,
    start: Instant,
}

#[derive(Clone)]
pub struct Shared(Arc<Inner>);

impl Shared {
    pub fn new(ctx: egui::Context, log: Option<File>) -> Self {
        Self(Arc::new(Inner {
            data: Mutex::new((Data::default(), log)),
            ctx,
            start: Instant::now(),
        }))
    }

    pub fn read<T: Default>(&self, f: impl FnOnce(&mut Data) -> T) -> T {
        self.0
            .data
            .lock()
            .map(|mut d| f(&mut d.0))
            .unwrap_or_default()
    }

    pub fn log(&self, text: impl Into<String>) {
        let line = format!(
            "{:8.3} {}",
            self.0.start.elapsed().as_secs_f32(),
            text.into()
        );
        if let Ok(mut data) = self.0.data.lock() {
            if let Some(file) = &mut data.1 {
                let _ = writeln!(file, "{line}");
            }
            data.0.lines.push(line);
        }
        self.0.ctx.request_repaint();
    }

    pub fn update(&self, update: Update) {
        self.read(|d| match update {
            Update::Hover(at) => d.hover = at,
            Update::Drop(action) => {
                d.dropped = d.hover.take().map(|at| (at, action));
            }
            Update::DragOver => d.release_button = true,
            Update::Button(serial) => {
                d.button_serial = Some(serial);
                d.input_serial = Some(serial);
            }
            Update::Key(serial, key) => {
                d.input_serial = Some(serial);
                if d.modifiers & CTRL != 0 {
                    d.ctrl_keys.push(key);
                }
            }
            Update::Modifiers(mods) => d.modifiers = mods,
            Update::Activation(token) => d.activation = Some(token),
        });
        self.0.ctx.request_repaint();
    }
}
