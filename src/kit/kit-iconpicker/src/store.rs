//! The textures of the pictures and the thread that loads them. One store per egui context,
//! kept in its data.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use kit_app::egui::{
    Color32, ColorImage, Context, Id, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use kit_xdg::Dirs;

use crate::source::{Listing, Picture, Query, Source, load};

/// Above this the textures are thrown away and loaded again when seen.
const MAX_TEXTURES: usize = 3000;
/// How soon to look again while something is being loaded.
const WAIT: Duration = Duration::from_millis(30);

enum Job {
    Picture { value: String, px: u32 },
    List(Query),
}

enum Done {
    Picture {
        key: (String, u32),
        picture: Option<Picture>,
    },
    List(Query, Box<Listing>),
}

enum Slot {
    Pending,
    Missing,
    Ready { texture: TextureHandle, mono: bool },
}

pub(crate) struct Store {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    pictures: HashMap<(String, u32), Slot>,
    /// The listing last asked for, once it is there.
    listing: Option<(Query, Option<Arc<Listing>>)>,
    pending: usize,
}

impl Store {
    pub fn new(dirs: Dirs, theme: Option<String>) -> Self {
        let (jobs, work) = mpsc::channel::<Job>();
        let (answer, done) = mpsc::channel();
        // Ends when the store is dropped.
        thread::spawn(move || {
            let mut source = Source::new(dirs, theme);
            for job in work {
                let result = match job {
                    Job::Picture { value, px } => {
                        let picture = source.file_of(&value).and_then(|file| load(&file, px));
                        Done::Picture {
                            key: (value, px),
                            picture,
                        }
                    }
                    Job::List(query) => {
                        let listing = source.list(&query);
                        Done::List(query, Box::new(listing))
                    }
                };
                if answer.send(result).is_err() {
                    break;
                }
            }
        });
        Self {
            jobs,
            done,
            pictures: HashMap::new(),
            listing: None,
            pending: 0,
        }
    }

    /// The store of this context.
    pub fn of(ctx: &Context) -> Arc<Mutex<Self>> {
        let id = Id::new("kit_iconpicker_store");
        if let Some(store) = ctx.data(|data| data.get_temp::<Arc<Mutex<Self>>>(id)) {
            return store;
        }
        let store = Arc::new(Mutex::new(Self::new(Dirs::from_env(), None)));
        ctx.data_mut(|data| data.insert_temp(id, store.clone()));
        store
    }

    /// Takes what the thread has finished and asks for another frame while it works.
    pub fn collect(&mut self, ctx: &Context) {
        while let Ok(done) = self.done.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match done {
                Done::Picture { key, picture } => {
                    let slot = match picture {
                        Some(p) => {
                            let size = [p.size, p.size];
                            let image = ColorImage::from_rgba_unmultiplied(size, &p.rgba);
                            let image = if p.mono { whitened(image) } else { image };
                            let texture = ctx.load_texture(
                                format!("iconpicker:{}:{}", key.0, key.1),
                                image,
                                TextureOptions::LINEAR,
                            );
                            Slot::Ready {
                                texture,
                                mono: p.mono,
                            }
                        }
                        None => Slot::Missing,
                    };
                    self.pictures.insert(key, slot);
                }
                Done::List(query, listing) => {
                    if let Some((wanted, slot)) = &mut self.listing
                        && *wanted == query
                    {
                        *slot = Some(Arc::new(*listing));
                    }
                }
            }
        }
        if self.pending > 0 {
            ctx.request_repaint_after(WAIT);
        }
    }

    fn send(&mut self, job: Job, ctx: &Context) {
        if self.jobs.send(job).is_ok() {
            self.pending += 1;
            ctx.request_repaint_after(WAIT);
        }
    }

    /// What `query` finds; `None` while it is read.
    pub fn listing(&mut self, ctx: &Context, query: &Query) -> Option<Arc<Listing>> {
        self.collect(ctx);
        if !matches!(&self.listing, Some((wanted, _)) if wanted == query) {
            self.listing = Some((query.clone(), None));
            self.send(Job::List(query.clone()), ctx);
        }
        self.listing.as_ref().and_then(|(_, l)| l.clone())
    }

    /// Forgets the listing, so that the next one is read again.
    pub fn forget_listing(&mut self) {
        self.listing = None;
    }

    /// The texture of a value that is no icon of the application, and whether it is to be
    /// tinted. `None` while it is loaded, and if there is no such picture.
    pub(crate) fn texture(
        &mut self,
        ctx: &Context,
        value: &str,
        px: u32,
    ) -> Option<(TextureHandle, bool)> {
        let key = (value.to_owned(), px);
        match self.pictures.get(&key) {
            Some(Slot::Ready { texture, mono }) => Some((texture.clone(), *mono)),
            Some(Slot::Pending | Slot::Missing) => {
                self.collect(ctx);
                None
            }
            None => {
                if self.pictures.len() >= MAX_TEXTURES {
                    self.pictures
                        .retain(|_, slot| matches!(slot, Slot::Pending));
                }
                self.pictures.insert(key, Slot::Pending);
                let value = value.to_owned();
                self.send(Job::Picture { value, px }, ctx);
                None
            }
        }
    }

    #[cfg(test)]
    pub fn is_missing(&self, value: &str, px: u32) -> bool {
        matches!(
            self.pictures.get(&(value.to_owned(), px)),
            Some(Slot::Missing)
        )
    }
}

/// White with the alpha of the picture, so that tinting gives exactly the wanted color.
fn whitened(mut image: ColorImage) -> ColorImage {
    for pixel in &mut image.pixels {
        let a = pixel.a();
        *pixel = Color32::from_rgba_premultiplied(a, a, a, a);
    }
    image
}

/// Draws the icon `value` into the square in the middle of `rect`. `color` is used for icons
/// of one gray color; colored pictures keep their colors. A picture that is still loaded
/// leaves the place empty and appears in a later frame.
pub fn paint(ui: &Ui, value: &str, rect: Rect, color: Color32) {
    if value.is_empty() {
        return;
    }
    let side = rect.width().min(rect.height());
    if kit_icons::svg(value).is_some() {
        kit_icons::icon_at(ui.painter(), value, rect.center(), side, color);
        return;
    }
    let px = (side * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let store = Store::of(ui.ctx());
    let found = store
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .texture(ui.ctx(), value, px);
    if let Some((texture, mono)) = found {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let place = Rect::from_center_size(rect.center(), vec2(side, side));
        let tint = if mono { color } else { Color32::WHITE };
        ui.painter().image(texture.id(), place, uv, tint);
    }
}
