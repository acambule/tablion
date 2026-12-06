use super::*;

fn parse(text: &str) -> (Theme, Vec<String>) {
    Theme::parse("t", text, &mut |_| None).unwrap()
}

fn rgb(r: u8, g: u8, b: u8) -> Option<Color32> {
    Some(Color32::from_rgb(r, g, b))
}

#[test]
fn reads_name_type_and_colors_with_comments() {
    let (t, problems) = parse(
        r##"{
          // a comment
          "name": "My Theme",
          "type": "light",
          "colors": { "panel.background": "#ffffff", "foreground": "#222222", },
        }"##,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!((t.name.as_str(), t.kind), ("My Theme", ThemeKind::Light));
    assert_eq!(t.color("panel.background"), rgb(255, 255, 255));
    assert_eq!(t.foreground(), Color32::from_rgb(0x22, 0x22, 0x22));
    assert_eq!(t.background(), Color32::WHITE);
    assert_eq!(
        t.first_color(&["nope", "foreground"]),
        rgb(0x22, 0x22, 0x22)
    );
}

#[test]
fn broken_entries_are_reported_but_do_not_spoil_the_rest() {
    let (t, problems) = parse(
        r##"{
          "type": "sepia",
          "colors": { "panel.background": "red", "foreground": "#101010" }
        }"##,
    );
    assert_eq!(problems.len(), 2, "{problems:#?}");
    assert!(problems.iter().any(|p| p.contains("panel.background")));
    assert_eq!(t.color("foreground"), rgb(0x10, 0x10, 0x10));
}

#[test]
fn the_kind_is_taken_from_the_background_when_type_is_missing() {
    let (t, _) = parse(r##"{ "colors": { "panel.background": "#fdf6e3" } }"##);
    assert_eq!(t.kind, ThemeKind::Light);
    let (t, _) = parse(r##"{ "colors": { "editor.background": "#002b36" } }"##);
    assert_eq!(t.kind, ThemeKind::Dark);
    let (t, _) = parse("{}");
    assert_eq!(t.kind, ThemeKind::Dark);
    assert_eq!(t.name, "t", "without a name the file stem is used");
    let (t, _) = parse(r#"{ "type": "hcLight" }"#);
    assert_eq!(t.kind, ThemeKind::Light);
}

#[test]
fn include_takes_the_parent_as_base_and_the_child_overrides() {
    let parent = r##"{
      "name": "Parent", "type": "dark",
      "colors": { "panel.background": "#111111", "foreground": "#eeeeee" }
    }"##;
    let child = r##"{
      "include": "./parent.json", "name": "Child",
      "colors": { "panel.background": "#222222" }
    }"##;
    let mut asked = Vec::new();
    let (t, problems) = Theme::parse("child", child, &mut |p| {
        asked.push(p.to_owned());
        Some(parent.to_owned())
    })
    .unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(asked, ["./parent.json"]);
    assert_eq!(t.name, "Child");
    assert_eq!(t.color("panel.background"), rgb(0x22, 0x22, 0x22));
    assert_eq!(t.color("foreground"), rgb(0xee, 0xee, 0xee));
}

#[test]
fn include_problems_are_reported_and_cycles_stop() {
    let (_, problems) =
        Theme::parse("x", r#"{ "include": "missing.json" }"#, &mut |_| None).unwrap();
    assert!(problems[0].contains("not found"));
    let (_, problems) = Theme::parse("x", r#"{ "include": "x.json" }"#, &mut |_| {
        Some(r#"{ "include": "x.json" }"#.to_owned())
    })
    .unwrap();
    assert!(
        problems.iter().any(|p| p.contains("too deeply")),
        "{problems:?}"
    );
    let (_, problems) = Theme::parse("x", r#"{ "include": "k.json" }"#, &mut |_| {
        Some("broken".into())
    })
    .unwrap();
    assert!(problems[0].contains("include"));
}

#[test]
fn unusable_files_are_errors() {
    assert!(Theme::parse("x", "not json", &mut |_| None).is_err());
    assert!(Theme::parse("x", "[1, 2]", &mut |_| None).is_err());
}
