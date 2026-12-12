use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kit_app::egui;

use crate::{AddError, Library, Page};

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#;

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
        Library::new(self.0.join("library"), self.0.join("config/iconpack"))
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
    page.apply();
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
