use super::*;
use crate::ThemeRegistry;

fn theme(text: &str) -> Theme {
    Theme::parse("t", text, &mut |_| None).unwrap().0
}

fn gap(a: Color32, b: Color32) -> f32 {
    (luminance(a) - luminance(b)).abs()
}

#[test]
fn both_builtin_themes_set_every_palette_field_opaque() {
    for t in ThemeRegistry::builtin().themes() {
        let p = ChromePalette::from_theme(t);
        for (name, c) in p.fields() {
            assert_eq!(c.a(), 255, "{} / {name} is not opaque", t.name);
            assert_ne!(c, Color32::TRANSPARENT, "{} / {name}", t.name);
        }
    }
}

#[test]
fn builtin_themes_define_every_key_so_no_fallback_is_needed() {
    // Removing a key must change the palette: proves the key is actually read.
    for t in ThemeRegistry::builtin().themes() {
        let p = ChromePalette::from_theme(t);
        assert_eq!(
            p.status_background,
            t.color("statusBar.background").unwrap()
        );
        assert_eq!(
            p.title_background,
            t.color("titleBar.activeBackground").unwrap()
        );
        assert_eq!(
            p.side_bar_background,
            t.color("sideBar.background").unwrap()
        );
        assert_eq!(p.tab_active_top, t.color("tab.activeBorderTop").unwrap());
        assert_eq!(p.border, t.color("panel.border").unwrap());
        assert_eq!(p.accent, t.color("focusBorder").unwrap());
    }
}

#[test]
fn builtin_chrome_pairs_have_enough_contrast() {
    for t in ThemeRegistry::builtin().themes() {
        let p = ChromePalette::from_theme(t);
        let n = &t.name;
        assert!(
            gap(p.title_background, p.title_foreground) >= 0.4,
            "{n}: title"
        );
        assert!(
            gap(p.title_background, p.title_inactive_foreground) >= 0.25,
            "{n}: title inactive"
        );
        assert!(
            gap(p.activity_bar_background, p.activity_bar_foreground) >= 0.4,
            "{n}: activity active"
        );
        assert!(
            gap(p.activity_bar_background, p.activity_bar_inactive) >= 0.2,
            "{n}: activity inactive"
        );
        assert!(
            gap(p.activity_bar_foreground, p.activity_bar_inactive) >= 0.1,
            "{n}: active vs inactive icon"
        );
        assert!(
            gap(p.side_bar_background, p.side_bar_foreground) >= 0.4,
            "{n}: side bar"
        );
        assert!(
            gap(p.tab_active_background, p.tab_active_foreground) >= 0.4,
            "{n}: active tab"
        );
        assert!(
            gap(p.tab_inactive_background, p.tab_inactive_foreground) >= 0.25,
            "{n}: inactive tab"
        );
        assert!(
            gap(p.tab_hover_background, p.tab_inactive_foreground) >= 0.25,
            "{n}: hovered tab"
        );
        assert!(
            gap(p.status_background, p.status_foreground) >= 0.4,
            "{n}: status bar"
        );
        assert!(
            gap(p.status_hover_background, p.status_foreground) >= 0.3,
            "{n}: status hover"
        );
        assert!(
            gap(p.menu_background, p.menu_foreground) >= 0.4,
            "{n}: menu"
        );
        assert!(
            gap(p.selection_background, p.selection_foreground) >= 0.4,
            "{n}: selection"
        );
        assert_ne!(p.activity_bar_background, p.side_bar_background, "{n}");
        assert_ne!(p.tab_hover_background, p.tab_bar_background, "{n}");
    }
}

#[test]
fn colors_come_from_the_theme_keys() {
    let t = theme(
        r##"{ "type": "dark", "colors": {
          "statusBar.background": "#007acc", "statusBar.foreground": "#ffffff",
          "titleBar.activeBackground": "#3c3c3c", "titleBar.activeForeground": "#cccccc",
          "titleBar.inactiveForeground": "#888888",
          "editorGroupHeader.tabsBackground": "#252526",
          "tab.activeBackground": "#1e1e1e", "tab.activeForeground": "#ffffff",
          "tab.inactiveBackground": "#2d2d2d", "tab.inactiveForeground": "#969696",
          "tab.hoverBackground": "#333333", "tab.activeBorderTop": "#ff8800",
          "panel.border": "#444444", "focusBorder": "#00ff00" } }"##,
    );
    let p = ChromePalette::from_theme(&t);
    let rgb = Color32::from_rgb;
    assert_eq!(p.status_background, rgb(0, 0x7a, 0xcc));
    assert_eq!(p.status_foreground, rgb(255, 255, 255));
    assert_eq!(p.title_background, rgb(0x3c, 0x3c, 0x3c));
    assert_eq!(p.title_foreground, rgb(0xcc, 0xcc, 0xcc));
    assert_eq!(p.title_inactive_foreground, rgb(0x88, 0x88, 0x88));
    assert_eq!(p.tab_bar_background, rgb(0x25, 0x25, 0x26));
    assert_eq!(p.tab_active_background, rgb(0x1e, 0x1e, 0x1e));
    assert_eq!(p.tab_inactive_background, rgb(0x2d, 0x2d, 0x2d));
    assert_eq!(p.tab_inactive_foreground, rgb(0x96, 0x96, 0x96));
    assert_eq!(p.tab_hover_background, rgb(0x33, 0x33, 0x33));
    assert_eq!(p.tab_active_top, rgb(0xff, 0x88, 0x00));
    assert_eq!(p.border, rgb(0x44, 0x44, 0x44));
    assert_eq!(p.accent, rgb(0, 0xff, 0));
    assert_eq!(
        p.activity_bar_active_border,
        rgb(0, 0xff, 0),
        "falls back to accent"
    );
}

#[test]
fn an_empty_theme_gives_a_complete_readable_palette() {
    for kind in ["dark", "light"] {
        let p = ChromePalette::from_theme(&theme(&format!(r#"{{ "type": "{kind}" }}"#)));
        for (name, c) in p.fields() {
            assert_eq!(c.a(), 255, "{kind} / {name}");
        }
        assert!(gap(p.title_background, p.title_foreground) >= 0.4, "{kind}");
        assert!(
            gap(p.activity_bar_background, p.activity_bar_foreground) >= 0.4,
            "{kind}"
        );
        assert!(
            gap(p.activity_bar_background, p.activity_bar_inactive) >= 0.1,
            "{kind}"
        );
        assert!(
            gap(p.tab_active_background, p.tab_active_foreground) >= 0.4,
            "{kind}"
        );
        assert!(
            gap(p.status_background, p.status_foreground) >= 0.4,
            "{kind}"
        );
        assert!(gap(p.menu_background, p.menu_foreground) >= 0.4, "{kind}");
        assert!(
            gap(p.selection_background, p.selection_foreground) >= 0.4,
            "{kind}"
        );
    }
}

#[test]
fn a_background_without_a_foreground_still_gets_readable_text() {
    for (kind, bg) in [
        ("dark", "#ffffff"),
        ("dark", "#007acc"),
        ("light", "#101010"),
    ] {
        let t = theme(&format!(
            r##"{{ "type": "{kind}", "colors": {{
              "statusBar.background": "{bg}", "titleBar.activeBackground": "{bg}",
              "tab.activeBackground": "{bg}", "activityBar.background": "{bg}",
              "menu.background": "{bg}" }} }}"##
        ));
        let p = ChromePalette::from_theme(&t);
        assert!(
            gap(p.status_background, p.status_foreground) >= 0.4,
            "{kind} {bg}"
        );
        assert!(
            gap(p.title_background, p.title_foreground) >= 0.4,
            "{kind} {bg}"
        );
        assert!(
            gap(p.tab_active_background, p.tab_active_foreground) >= 0.4,
            "{kind} {bg}"
        );
        assert!(
            gap(p.activity_bar_background, p.activity_bar_foreground) >= 0.4,
            "{kind} {bg}"
        );
        assert!(
            gap(p.menu_background, p.menu_foreground) >= 0.4,
            "{kind} {bg}"
        );
    }
}

#[test]
fn translucent_colors_are_flattened() {
    let t = theme(
        r##"{ "type": "dark", "colors": { "statusBar.background": "#000000",
          "statusBarItem.hoverBackground": "#ffffff80" } }"##,
    );
    let p = ChromePalette::from_theme(&t);
    assert_eq!(p.status_hover_background.a(), 255);
    assert!(luminance(p.status_hover_background) > 0.4);
}

#[test]
fn selected_text_is_readable_on_the_selection_color() {
    for text in [
        r##"{ "type": "dark", "colors": { "list.activeSelectionBackground": "#264f78", "foreground": "#264f78" } }"##,
        r##"{ "type": "light", "colors": { "list.activeSelectionBackground": "#add6ff", "foreground": "#add6ff" } }"##,
        r#"{ "type": "dark" }"#,
        r#"{ "type": "light" }"#,
    ] {
        let v = visuals(&theme(text));
        assert!(
            gap(v.selection.bg_fill, v.selection.stroke.color) >= 0.4,
            "{text}"
        );
    }
    for t in ThemeRegistry::builtin().themes() {
        let v = visuals(t);
        assert!(
            gap(v.selection.bg_fill, v.selection.stroke.color) >= 0.4,
            "{}",
            t.name
        );
    }
}

#[test]
fn text_is_readable_in_every_widget_state_of_every_builtin_theme() {
    for t in ThemeRegistry::builtin().themes() {
        let v = visuals(t);
        let states = [
            ("noninteractive", &v.widgets.noninteractive),
            ("inactive", &v.widgets.inactive),
            ("hovered", &v.widgets.hovered),
            ("active", &v.widgets.active),
            ("open", &v.widgets.open),
        ];
        for (name, w) in states {
            assert!(
                gap(w.bg_fill, w.fg_stroke.color) >= 0.3,
                "{} / {name}: text too faint",
                t.name
            );
        }
        assert!(
            gap(v.panel_fill, v.widgets.noninteractive.fg_stroke.color) >= 0.4,
            "{}: text on panel",
            t.name
        );
    }
}

#[test]
fn visuals_follow_the_kind_and_take_theme_colors() {
    let dark = visuals(&theme(
        r##"{ "type": "dark", "colors": { "panel.background": "#202530" } }"##,
    ));
    assert!(dark.dark_mode);
    assert_eq!(dark.panel_fill, Color32::from_rgb(0x20, 0x25, 0x30));
    let light = visuals(&theme(r#"{ "type": "light" }"#));
    assert!(!light.dark_mode);
    assert!(luminance(light.panel_fill) > 0.5);
    assert_ne!(
        dark.widgets.inactive.bg_fill,
        dark.widgets.noninteractive.bg_fill
    );
    let builtin = ThemeRegistry::builtin();
    assert!(visuals(builtin.get("Default Dark").unwrap()).dark_mode);
    assert!(!visuals(builtin.get("Default Light").unwrap()).dark_mode);
}

#[test]
fn the_palette_can_be_stored_in_and_read_from_the_context() {
    let ctx = egui::Context::default();
    assert_eq!(ChromePalette::load(&ctx), None);
    let p = ChromePalette::from_theme(ThemeRegistry::builtin().get("Default Dark").unwrap());
    p.store(&ctx);
    assert_eq!(ChromePalette::load(&ctx), Some(p));
}

#[test]
fn tinting_sets_every_widget_state() {
    let mut v = Visuals::dark();
    tint_foreground(&mut v, Color32::from_rgb(1, 2, 3));
    assert_eq!(v.override_text_color, Some(Color32::from_rgb(1, 2, 3)));
    assert_eq!(
        v.widgets.hovered.fg_stroke.color,
        Color32::from_rgb(1, 2, 3)
    );
    assert_eq!(
        v.widgets.noninteractive.fg_stroke.color,
        Color32::from_rgb(1, 2, 3)
    );
}
