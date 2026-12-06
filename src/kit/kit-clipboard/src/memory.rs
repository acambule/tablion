//! The clipboard inside the process: it keeps the formats that a real clipboard would hand out,
//! so that tests go through the same encoding and decoding.

use std::sync::Mutex;

use crate::formats::{self, FileList};
use crate::{Error, Event};

#[derive(Default)]
struct State {
    /// What is in the clipboard, as formats.
    formats: Vec<(String, Vec<u8>)>,
    own: Option<FileList>,
    events: Vec<Event>,
    dragged: Option<FileList>,
}

#[derive(Default)]
pub struct Memory(Mutex<State>);

impl Memory {
    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> Option<T> {
        self.0.lock().ok().map(|mut s| f(&mut s))
    }

    pub fn offer(&self, list: FileList) -> Result<(), Error> {
        self.with(|s| {
            s.formats = formats::payload(&list);
            s.own = Some(list);
        })
        .ok_or(Error::Gone)
    }

    pub fn clear(&self) {
        self.with(|s| {
            if s.own.take().is_some() {
                s.formats.clear();
            }
        });
    }

    pub fn own(&self) -> Option<FileList> {
        self.with(|s| s.own.clone()).flatten()
    }

    pub fn has_files(&self) -> bool {
        self.with(|s| {
            let names: Vec<String> = s.formats.iter().map(|(m, _)| m.clone()).collect();
            formats::offers_files(&names)
        })
        .unwrap_or(false)
    }

    pub fn read(&self) -> Result<Option<FileList>, Error> {
        let parts = self.with(|s| s.formats.clone()).ok_or(Error::Gone)?;
        formats::parse(&parts).map_err(|_| Error::TooMany)
    }

    pub fn poll(&self) -> Vec<Event> {
        self.with(|s| std::mem::take(&mut s.events))
            .unwrap_or_default()
    }

    pub fn take_over(&self, parts: Vec<(String, Vec<u8>)>) {
        self.with(|s| {
            s.formats = parts;
            if s.own.take().is_some() {
                s.events.push(Event::Lost);
            }
        });
    }

    pub fn push(&self, event: Event) {
        self.with(|s| s.events.push(event));
    }

    pub fn start_drag(&self, list: FileList) -> Result<(), Error> {
        self.with(|s| s.dragged = Some(list)).ok_or(Error::Gone)
    }

    pub fn dragged(&self) -> Option<FileList> {
        self.with(|s| s.dragged.clone()).flatten()
    }

    pub fn paste_key(&self) {
        self.with(|s| s.events.push(Event::PasteKey));
    }
}
