use resvg::{tiny_skia, usvg};

/// Rasterized icon: straight (non-premultiplied) RGBA, `size` x `size` pixels.
pub struct Raster {
    pub size: usize,
    pub rgba: Vec<u8>,
}

/// Renders `svg` into a `px` x `px` image (clamped to 1..=512), centered and scaled to fit.
/// All pixels are white (`255,255,255`); only the alpha channel carries the shape.
pub fn render(svg: &str, px: u32) -> Result<Raster, String> {
    let mut raster = render_color(&svg.replace("currentColor", "#000000"), px)?;
    for [r, g, b, _] in raster.rgba.as_chunks_mut::<4>().0 {
        (*r, *g, *b) = (255, 255, 255);
    }
    Ok(raster)
}

/// Like [`render`], but the image keeps its colors (pictures such as the icons of a desktop
/// theme).
pub fn render_color(svg: &str, px: u32) -> Result<Raster, String> {
    let px = px.clamp(1, 512);
    // An icon is complete in itself: what it links to is not read, neither files nor data (packs
    // come from others).
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_str(svg, &options).map_err(|e| format!("invalid SVG: {e}"))?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px).ok_or("invalid size")?;

    let size = tree.size();
    let scale = (px as f32 / size.width()).min(px as f32 / size.height());
    let dx = (px as f32 - size.width() * scale) / 2.0;
    let dy = (px as f32 - size.height() * scale) / 2.0;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut rgba = Vec::with_capacity((px * px * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(Raster {
        size: px as usize,
        rgba,
    })
}
