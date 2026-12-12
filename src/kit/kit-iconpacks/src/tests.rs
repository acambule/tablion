use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kit_app::egui;

use crate::{AddError, DOWNLOADS, Download, Library, Page};

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#;

/// The chosen mapping is one for the whole program: tests that set it take turns.
fn turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A folder of its own in the temp folder, gone again at the end.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kit-iconpacks-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn library(&self) -> Library {
        Library::new(self.0.join("library"), self.0.join("config"))
    }

    fn file(&self, path: &str, content: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// A source as packs come: the icons in a folder, the files about them above.
    fn source(&self, name: &str) -> PathBuf {
        self.file(&format!("{name}/icons/star.svg"), SVG);
        self.file(&format!("{name}/icons/trash.svg"), SVG);
        self.file(&format!("{name}/icons/readme.txt"), "no icon");
        self.file(&format!("{name}/LICENSE"), "free");
        self.0.join(name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_folder_becomes_a_pack_and_goes_again() {
    let temp = Temp::new("folder");
    let library = temp.library();
    let pack = library.add(&temp.source("My Icons"), &[]).unwrap();
    assert_eq!(pack.info.id, "my-icons");
    assert_eq!(pack.info.icons, 2);
    assert_eq!(pack.info.license.as_deref(), Some("LICENSE"));
    assert!(!pack.info.mapped);
    assert_eq!(library.load().len(), 1);
    assert!(matches!(
        library.add(&temp.0.join("My Icons"), &[]),
        Err(AddError::Exists(_))
    ));
    library.remove("my-icons").unwrap();
    assert!(library.load().is_empty());
}

#[test]
fn a_mapping_names_icons_of_its_pack() {
    let temp = Temp::new("mapping");
    let source = temp.source("mapped");
    temp.file(
        "mapped/mapping.jsonc",
        "{ // mine\n \"test.a\": \"star\", \"test.b\": \"other:x\" }",
    );
    temp.file(
        "mapped/pack.jsonc",
        r#"{ "name": "Nice", "license": "MIT" }"#,
    );
    let pack = temp.library().add(&source, &[]).unwrap();
    assert_eq!((pack.info.name.as_str(), pack.info.mapped), ("Nice", true));
    assert_eq!(pack.info.license.as_deref(), Some("MIT"));
    let mapping = pack.mapping.unwrap();
    assert!(mapping.contains("\"mapped:star\"") && mapping.contains("\"other:x\""));
}

#[test]
fn what_is_no_pack_is_refused_and_leaves_nothing() {
    let temp = Temp::new("refused");
    let library = temp.library();
    temp.file("empty/readme.txt", "nothing");
    temp.file("a.tar", "x");
    assert!(matches!(
        library.add(&temp.0.join("empty"), &[]),
        Err(AddError::NoIcons)
    ));
    assert!(matches!(
        library.add(&temp.0.join("a.tar"), &[]),
        Err(AddError::NotASource)
    ));
    let taken = ["mine".to_owned()];
    assert!(matches!(
        library.add(&temp.source("mine"), &taken),
        Err(AddError::Exists(_))
    ));
    assert!(matches!(
        library.add(&temp.source("codicons"), &[]),
        Err(AddError::Exists(_))
    ));
    assert!(library.load().is_empty());
    assert!(library.remove("..").is_err());
}

#[cfg(unix)]
#[test]
fn links_in_a_source_are_not_followed() {
    let temp = Temp::new("links");
    let source = temp.source("linked");
    temp.file("outside.svg", SVG);
    std::os::unix::fs::symlink(temp.0.join("outside.svg"), source.join("icons/out.svg")).unwrap();
    assert_eq!(temp.library().add(&source, &[]).unwrap().info.icons, 2);
}

#[test]
fn a_zip_file_becomes_a_pack() {
    let temp = Temp::new("zip");
    let source = temp.source("zipped");
    let zip = temp.0.join("zipped.zip");
    let made = std::process::Command::new("zip")
        .args(["-q", "-r"])
        .arg(&zip)
        .arg(".")
        .current_dir(&source)
        .status();
    // Without the programs there is nothing to test.
    if !made.is_ok_and(|s| s.success()) {
        return;
    }
    let pack = temp.library().add(&zip, &[]).unwrap();
    assert_eq!(pack.info.icons, 2);
    let left: Vec<_> = fs::read_dir(temp.0.join("library")).unwrap().collect();
    assert_eq!(left.len(), 1, "no working folders stay behind");
}

fn wait(page: &mut Page) {
    let begun = Instant::now();
    while page.busy() && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
        page.poll();
    }
}

#[test]
fn the_chosen_pack_draws_the_interface_after_apply_and_is_remembered() {
    let _turn = turn();
    let temp = Temp::new("page");
    let source = temp.source("page-pack");
    temp.file("page-pack/mapping.jsonc", r#"{ "test.page": "star" }"#);
    let ctx = egui::Context::default();
    let mut page = Page::new(temp.library());
    page.add(&ctx, source);
    wait(&mut page);
    assert_eq!(page.ids(), ["page-pack"]);
    assert!(kit_icons::svg("page-pack:star").is_some());
    assert!(kit_icons::svg("test.page").is_none(), "not chosen yet");

    page.pending_for_test("page-pack");
    assert!(page.dirty());
    page.apply(&ctx);
    assert!(kit_icons::svg("test.page").is_some());
    assert_eq!(page.chosen(), Some("page-pack"));
    // The choice is written by a thread.
    let begun = Instant::now();
    while temp.library().chosen().is_none() && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(temp.library().chosen().as_deref(), Some("page-pack"));

    page.remove_for_test(&ctx, "page-pack");
    wait(&mut page);
    assert!(page.ids().is_empty() && page.chosen().is_none());
    assert!(kit_icons::svg("page-pack:star").is_none());
}

#[test]
fn an_edited_mapping_is_applied_and_written() {
    let _turn = turn();
    let temp = Temp::new("edit");
    let ctx = egui::Context::default();
    let mut page = Page::new(temp.library());
    page.add(&ctx, temp.source("edit-pack"));
    wait(&mut page);

    page.edit_for_test(Some("edit-pack"), "test.edit", Some("edit-pack:star"));
    assert!(page.dirty());
    assert!(
        kit_icons::svg("test.edit").is_none(),
        "nothing before apply"
    );
    page.apply(&ctx);
    wait(&mut page);
    assert!(!page.dirty());
    // The pack has a mapping now; its own icons are written without its name.
    let file = temp.0.join("library/edit-pack/mapping.jsonc");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"test.edit\": \"star\""), "{text}");
    assert!(temp.library().load()[0].info.mapped);

    page.pending_for_test("edit-pack");
    page.apply(&ctx);
    assert!(kit_icons::svg("test.edit").is_some());

    // Taking the last entry away removes the file, and the pack is no longer in use.
    page.edit_for_test(Some("edit-pack"), "test.edit", None);
    page.apply(&ctx);
    wait(&mut page);
    assert!(!file.exists() && page.chosen().is_none());
    assert!(kit_icons::svg("test.edit").is_none());
}

#[test]
fn the_changes_of_the_user_keep_a_file_written_by_hand() {
    let temp = Temp::new("user");
    let by_hand = "// mine\n{ \"test.kept\": \"a:b\" }";
    temp.file("config/icons.jsonc", by_hand);
    let library = temp.library();
    let mut mapping = library.user_mapping();
    assert_eq!(mapping.get("test.kept").map(String::as_str), Some("a:b"));
    mapping.insert("test.more".into(), "a:c".into());
    library.save_user_mapping(&mapping).unwrap();
    library.save_user_mapping(&mapping).unwrap();
    assert_eq!(library.user_mapping(), mapping);
    let backup = temp.0.join("config/icons.jsonc.bak");
    assert_eq!(fs::read_to_string(backup).unwrap(), by_hand);
    mapping.clear();
    library.save_user_mapping(&mapping).unwrap();
    assert!(!library.user_file().exists());
}

#[test]
fn the_mapping_page_draws() {
    crate::register_catalogs();
    let temp = Temp::new("draw");
    let ctx = egui::Context::default();
    let mut page = Page::new(temp.library());
    for _ in 0..3 {
        ctx.run_ui(egui::RawInput::default(), |ui| page.mapping_ui(ui))
            .textures_delta
            .clear();
    }
    assert!(!page.dirty());
}

#[test]
fn every_download_is_safe_to_take_and_maps_all_functions_of_the_kit() {
    let functions = kit_icons::names();
    for pack in DOWNLOADS {
        assert!(pack.url.starts_with("https://") && pack.url.contains(pack.version));
        assert!(pack.url.ends_with(".zip") || pack.url.ends_with(".tgz"));
        assert_eq!(pack.sha256.len(), 64);
        let mapping: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&kit_jsonc::to_json(pack.mapping)).unwrap();
        let prefix = format!("{}:", pack.id);
        assert!(
            mapping.values().all(|t| t.starts_with(&prefix)),
            "{}",
            pack.id
        );
        for function in functions.iter().filter(|f| !f.starts_with("test.")) {
            assert!(mapping.contains_key(*function), "{}: {function}", pack.id);
        }
    }
}

#[test]
fn a_downloaded_archive_is_checked_before_it_is_taken() {
    let temp = Temp::new("archive");
    temp.file("tree/package/icons/outline/star.svg", SVG);
    temp.file("tree/package/icons/filled/moon.svg", SVG);
    temp.file("tree/package/LICENSE", "free");
    let archive = temp.0.join("a.tgz");
    let made = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(temp.0.join("tree"))
        .arg("package")
        .status();
    let sum = std::process::Command::new("sha256sum")
        .arg(&archive)
        .output();
    let (Ok(made), Ok(sum)) = (made, sum) else {
        return;
    };
    if !made.success() {
        return;
    }
    let sum = String::from_utf8_lossy(&sum.stdout);
    let mut pack = Download {
        id: "made",
        name: "Made",
        version: "1",
        license: "MIT",
        url: "https://example.invalid/made-1.tgz",
        sha256: "0000000000000000000000000000000000000000000000000000000000000000",
        folder: "package/icons/outline",
        mapping: "{}",
    };
    let library = temp.library();
    assert!(matches!(
        library.add_archive(&pack, &archive, &[]),
        Err(AddError::Checksum)
    ));
    assert!(library.load().is_empty());

    pack.sha256 = Box::leak(
        sum.split_whitespace()
            .next()
            .unwrap()
            .to_owned()
            .into_boxed_str(),
    );
    let loaded = library.add_archive(&pack, &archive, &[]).unwrap();
    assert_eq!((loaded.info.name.as_str(), loaded.info.icons), ("Made", 1));
    assert_eq!(loaded.info.license.as_deref(), Some("MIT"));
    assert!(temp.0.join("library/made/LICENSE").exists());
    let left = fs::read_dir(temp.0.join("library")).unwrap().count();
    assert_eq!(left, 1, "no working folders stay behind");
}

#[test]
fn a_shipped_mapping_makes_a_pack_fit_for_the_interface() {
    let _turn = turn();
    let temp = Temp::new("shipped");
    let ctx = egui::Context::default();
    let mut page = Page::new(temp.library());
    page.extend("shipped-pack", r#"{ "test.shipped": "shipped-pack:star" }"#);
    page.add(&ctx, temp.source("shipped-pack"));
    wait(&mut page);
    page.pending_for_test("shipped-pack");
    page.apply(&ctx);
    assert_eq!(page.chosen(), Some("shipped-pack"));
    assert!(kit_icons::svg("test.shipped").is_some());
    // Nothing of it is written into the pack.
    assert!(!temp.0.join("library/shipped-pack/mapping.jsonc").exists());
}

#[test]
fn the_catalogs_match() {
    let problems = kit_app::testing::catalog_problems(kit_app::Catalogs {
        en: crate::EN,
        de: crate::DE,
    });
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn the_library_is_shared_below_the_data_folder() {
    let root = Library::shared_root();
    assert!(root.is_none_or(|r| r.ends_with(Path::new("kit-iconpacks"))));
}
