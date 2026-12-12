use std::collections::HashMap;

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};

use crate::{names, render, svg};

/// Hands out white/alpha icon textures, rendered once per (icon, pixel size).
#[derive(Default)]
pub struct IconManager {
    cache: HashMap<(String, u32), Option<TextureHandle>>,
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
        if !self.cache.contains_key(&key) {
            let tex = self.load(ctx, name, px);
            self.cache.insert(key.clone(), tex);
        }
        self.cache.get(&key)?.as_ref().map(TextureHandle::id)
    }

    fn load(&mut self, ctx: &Context, name: &str, px: u32) -> Option<TextureHandle> {
        let source = svg(name)?;
        self.renders += 1;
        let raster = render(source, px).ok()?;
        let image = ColorImage::from_rgba_unmultiplied([raster.size, raster.size], &raster.rgba);
        Some(ctx.load_texture(format!("icon:{name}:{px}"), image, TextureOptions::LINEAR))
    }
}
