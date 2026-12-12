use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use kit_app::egui::{self, Context};
use kit_xdg::Dirs;

use crate::source::{Query, Source, is_mono, load};
use crate::store::Store;

const BLACK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#232629"/></svg>"##;
const TWO_COLORS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="4" height="8" fill="#ff0000"/><rect x="4" width="4" height="8" fill="#0000ff"/></svg>"##;

/// A folder with a theme `t` and pictures of the user; removed when dropped.
struct Desktop(PathBuf);

impl Desktop {
    fn new(name: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("kit-iconpicker-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let desktop = Self(base);
        desktop.put("icons/t/index.theme", "[Icon Theme]");
        desktop.put("icons/t/actions/22/go.svg", BLACK);
        desktop.put("icons/loose.svg", TWO_COLORS);
        desktop.put("icons/app/sub/mine.svg", TWO_COLORS);
        desktop.put("icons/app/readme.txt", "no picture");
        desktop
    }

    fn put(&self, path: &str, text: &str) -> PathBuf {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }

    fn source(&self) -> Source {
        let dirs = Dirs {
            data: vec![self.0.clone()],
            ..Dirs::default()
        };
        Source::new(dirs, Some("t".to_owned()))
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_catalogs_have_the_same_texts() {
    let keys = |text: &str| -> Vec<String> {
        kit_app::kit_i18n::parse(text)
            .unwrap()
            .into_keys()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    assert_eq!(keys(crate::EN), keys(crate::DE));
}

#[test]
fn icons_of_the_theme_and_own_pictures_are_listed() {
    let desktop = Desktop::new("list");
    let listing = desktop.source().list(&Query {
        folders: vec!["app".to_owned()],
        ..Query::default()
    });
    assert_eq!(listing.themes, ["t"]);
    let theme: Vec<_> = listing
        .theme
        .iter()
        .map(|e| (e.value.as_str(), e.category.as_str()))
        .collect();
    assert_eq!(theme, [("go", "actions")]);
    let own: Vec<_> = listing.own.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(own, ["app/sub/mine.svg", "loose.svg"]);
    assert!(listing.own.iter().all(|e| e.value.starts_with('/')));
}

#[test]
fn a_name_and_a_path_both_give_a_picture_and_gray_ones_are_tinted() {
    let desktop = Desktop::new("load");
    let mut source = desktop.source();
    let gray = load(&source.file_of("go").unwrap(), 16).unwrap();
    assert!(gray.mono);
    assert_eq!(gray.rgba.len(), 16 * 16 * 4);
    let path = desktop.0.join("icons/loose.svg");
    let colored = load(&source.file_of(path.to_str().unwrap()).unwrap(), 16).unwrap();
    assert!(!colored.mono);
    assert!(source.file_of("nothing").is_none());
    assert!(!is_mono(&[0; 16]));
}

#[test]
fn a_png_is_scaled_into_the_square() {
    let desktop = Desktop::new("png");
    let file = desktop.0.join("wide.png");
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 4, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[255, 0, 0, 255].repeat(8))
        .unwrap();
    writer.finish().unwrap();
    fs::write(&file, bytes).unwrap();
    let picture = load(&file, 8).unwrap();
    let alpha = |x: usize, y: usize| picture.rgba[(y * 8 + x) * 4 + 3];
    assert_eq!(
        (alpha(0, 0), alpha(0, 4), alpha(7, 4), alpha(0, 7)),
        (0, 255, 255, 0)
    );
    assert!(!picture.mono);
}

#[test]
fn the_store_loads_on_its_thread() {
    let desktop = Desktop::new("store");
    let dirs = Dirs {
        data: vec![desktop.0.clone()],
        ..Dirs::default()
    };
    let ctx = Context::default();
    let mut store = Store::new(dirs, Some("t".to_owned()));
    let query = Query::default();
    let mut found = None;
    for _ in 0..200 {
        found = store.listing(&ctx, &query);
        if found.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(found.unwrap().theme.len(), 1);
    let mut picture = None;
    for _ in 0..200 {
        picture = store.texture(&ctx, "go", 16);
        store.texture(&ctx, "nothing", 16);
        if picture.is_some() && store.is_missing("nothing", 16) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(picture.is_some_and(|(_, mono)| mono));
    assert!(store.is_missing("nothing", 16));
}

#[test]
fn the_dialog_draws_and_reports_nothing_until_it_is_left() {
    crate::register_catalogs();
    let ctx = Context::default();
    let mut picker = crate::IconPicker::new("add").reset_label("None");
    let mut outcome = None;
    for _ in 0..3 {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            outcome = picker.show(ui.ctx());
        })
        .textures_delta
        .clear();
    }
    assert_eq!(outcome, None);
    let escape = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let input = egui::RawInput {
        events: vec![escape],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| outcome = picker.show(ui.ctx()))
        .textures_delta
        .clear();
    assert_eq!(outcome, Some(crate::Outcome::Cancelled));
}

#[test]
fn an_icon_of_a_pack_is_drawn_and_the_dialog_opens_on_the_packs() {
    let ctx = Context::default();
    let mut picker = crate::IconPicker::new("codicons:trash");
    for _ in 0..3 {
        let mut outcome = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            outcome = picker.show(ui.ctx());
            crate::paint(
                ui,
                "codicons:trash",
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(16.0, 16.0)),
                egui::Color32::WHITE,
            );
        })
        .textures_delta
        .clear();
        assert_eq!(outcome, None);
    }
    assert!(picker.shows_pack("codicons"));
}
