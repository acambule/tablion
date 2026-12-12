use crate::{IconManager, names, render, svg};

#[test]
fn every_name_renders_non_blank_white() {
    for name in names() {
        // What other tests register is not meant to be drawn.
        if name.starts_with("test.") {
            continue;
        }
        let source = svg(name).expect("an icon");
        assert!(source.contains("<svg"), "{name}: not an SVG");
        for points in [16.0_f32, 24.0] {
            for ppp in [1.0_f32, 2.0] {
                let px = (points * ppp) as u32;
                let r = render(source, px).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(r.size as u32, px);
                assert_eq!(r.rgba.len(), (px * px * 4) as usize);
                let mut opaque = 0;
                for p in r.rgba.chunks(4) {
                    if p[3] > 0 {
                        opaque += 1;
                        assert_eq!(&p[..3], &[255, 255, 255], "{name} not white");
                    }
                }
                assert!(opaque > 0, "{name} blank at {points}pt @{ppp}x");
                assert!(opaque < (px * px) as usize, "{name} fully filled");
            }
        }
    }
}

#[test]
fn names_sorted_unique_and_resolvable() {
    let m = IconManager::new();
    let names = m.names();
    assert!(names.windows(2).all(|w| w[0] < w[1]));
    for n in names {
        assert!(m.has(n));
        assert!(svg(n).is_some());
    }
}

#[test]
fn required_names_present() {
    let m = IconManager::new();
    for n in [
        "activity.files",
        "activity.media",
        "activity.notes",
        "activity.references",
        "activity.history",
        "activity.settings",
        "panel.messages",
        "panel.log",
        "panel.properties",
        "panel.welcome",
        "window.close",
        "window.minimize",
        "window.maximize",
        "window.restore",
        "tab.close",
        "status.language",
        "status.bottom",
        "file.new",
        "file.open",
        "file.save",
        "edit.undo",
        "edit.redo",
        "view.sidebar",
        "add",
        "search",
        "refresh",
        "trash",
        "copy",
    ] {
        assert!(m.has(n), "missing {n}");
    }
}

#[test]
fn unknown_name_is_none() {
    let ctx = egui::Context::default();
    let mut m = IconManager::new();
    assert!(!m.has("nope"));
    assert!(m.texture(&ctx, "nope", 16.0).is_none());
    assert!(m.texture(&ctx, "nope", 16.0).is_none());
    assert_eq!(m.render_count(), 0);
}

#[test]
fn cache_avoids_rerendering() {
    let ctx = egui::Context::default();
    let mut m = IconManager::new();
    let a = m.texture(&ctx, "add", 16.0).expect("texture");
    let b = m.texture(&ctx, "add", 16.0).expect("texture");
    assert_eq!(a, b);
    assert_eq!(m.render_count(), 1);
    m.texture(&ctx, "add", 24.0).expect("texture");
    assert_eq!(m.render_count(), 2);
    // 16 points at 2x is a distinct 32 px entry.
    m.texture(&ctx, "add", 32.0).expect("texture");
    assert_eq!(m.render_count(), 3);
}

#[test]
fn an_application_can_add_icons() {
    let square = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#;
    assert_eq!(svg("test.own"), None);
    crate::register(&[("test.own", square), ("test.other", square)]);
    assert_eq!(svg("test.own"), Some(square));
    assert!(IconManager::new().has("test.own"));
    assert!(IconManager::new().names().contains(&"test.other"));
    // The same name again replaces the source and does not add a second entry.
    crate::register(&[("test.own", "<svg/>")]);
    assert_eq!(svg("test.own"), Some("<svg/>"));
    assert_eq!(names().iter().filter(|n| **n == "test.own").count(), 1);
}

#[test]
fn an_application_adds_a_pack_and_says_what_it_is_for() {
    crate::register_pack("test-pack", &[("square", "<svg/>")]);
    let problems = crate::register_mapping(
        "{ \"test.square\": \"test-pack:square\", \"test.none\": \"test-pack:no\" }",
    )
    .expect("a mapping");
    assert_eq!(problems.len(), 1);
    assert_eq!(svg("test.square"), Some("<svg/>"));
    assert_eq!(svg("test.none"), None);
}
