use std::collections::HashMap;

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};

use crate::{names, render, svg};

/// The source a texture was made from (its address: sources live as long as the program) and
/// the texture.
type Cached = (Option<usize>, Option<TextureHandle>);

/// Hands out white/alpha icon textures, rendered once per (icon, pixel size).
#[derive(Default)]
pub struct IconManager {
    cache: HashMap<(String, u32), Cached>,
    renders: usize,
}

impl IconManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a logical icon name exists.
    pub fn has(&self, name: &str) -> bool {
        svg(name).is_some()
    }

    /// All functions that have an icon, sorted, the application's own included.
    pub fn names(&self) -> Vec<&'static str> {
        names()
    }

    /// Number of rasterizations performed so far (cache misses).
    pub fn render_count(&self) -> usize {
        self.renders
    }

    /// Texture for `name` at `size_points` UI points, rendered at the context's
    /// `pixels_per_point`. `None` for unknown names or render failures. The texture is white;
    /// tint it when painting.
    pub fn texture(&mut self, ctx: &Context, name: &str, size_points: f32) -> Option<TextureId> {
        let px = (size_points * ctx.pixels_per_point()).round().max(1.0) as u32;
        let key = (name.to_owned(), px);
        // A pack or a mapping may have changed: then another picture stands for the name.
        let source = svg(name);
        let fresh = |cached: &Cached| cached.0 == source.map(|s| s.as_ptr() as usize);
        if !self.cache.get(&key).is_some_and(fresh) {
            let tex = source.and_then(|source| self.load(ctx, name, source, px));
            self.cache
                .insert(key.clone(), (source.map(|s| s.as_ptr() as usize), tex));
        }
        self.cache.get(&key)?.1.as_ref().map(TextureHandle::id)
    }

    fn load(&mut self, ctx: &Context, name: &str, source: &str, px: u32) -> Option<TextureHandle> {
        self.renders += 1;
        let raster = render(source, px).ok()?;
        let image = ColorImage::from_rgba_unmultiplied([raster.size, raster.size], &raster.rgba);
        Some(ctx.load_texture(format!("icon:{name}:{px}"), image, TextureOptions::LINEAR))
    }
}
