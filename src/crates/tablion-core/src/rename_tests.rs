use std::collections::HashSet;

use crate::rename::*;

fn items(list: &[&str]) -> Vec<Item> {
    list.iter()
        .map(|n| Item {
            name: (*n).to_owned(),
            dir: "/d".to_owned(),
        })
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn run(list: &[&str], rule: &str, regex: bool) -> Plan {
    plan(&self::items(list), rule, regex, "/d", &HashSet::new())
}

fn news(plan: &Plan) -> Vec<&str> {
    plan.rows.iter().map(|r| r.new.as_str()).collect()
}

#[test]
fn names_split_like_the_usual_rule() {
    assert_eq!(split_name("a.tar.gz"), ("a.tar", ".gz"));
    assert_eq!(split_name(".bashrc"), (".bashrc", ""));
    assert_eq!(split_name("name."), ("name.", ""));
    assert_eq!(split_name("plain"), ("plain", ""));
}

#[test]
fn a_text_without_braces_is_a_base_name_with_numbers_from_the_second_file() {
    let p = run(&["a.jpg", "b.jpg", "c"], "Urlaub", false);
    assert_eq!(news(&p), ["Urlaub.jpg", "Urlaub 2.jpg", "Urlaub 3"]);
    assert!(p.can_apply());
}

#[test]
fn tokens_fill_name_stem_ending_and_padded_numbers() {
    let p = run(&["a.txt", "b.tar.gz"], "{stem}_{0n}{ext}", false);
    assert_eq!(news(&p), ["a_01.txt", "b.tar_02.gz"]);
    let p = run(&["a.txt"], "{00n}-{name}", false);
    assert_eq!(news(&p), ["001-a.txt"]);
    let p = run(&["a.txt"], "{{{stem}}}{ext}", false);
    assert_eq!(news(&p), ["{a}.txt"]);
}

#[test]
fn an_empty_rule_changes_nothing_and_bad_rules_are_named() {
    let p = run(&["a"], "  ", false);
    assert_eq!(news(&p), ["a"]);
    assert!(!p.can_apply());
    for rule in ["{nope}", "{stem", "{stem}}", "{g1}", "{}"] {
        assert_eq!(
            run(&["a"], rule, false).problem(),
            Some(Problem::BadRule),
            "{rule}"
        );
    }
}

#[test]
fn the_regex_mode_takes_groups_and_months() {
    let rule = r"(.*) (\d{2}) (\d{4}) => {g1} {g3} {g2} {month_name_de:g2}{ext}";
    let p = run(&["Rechnung 07 2025.pdf"], rule, true);
    assert_eq!(news(&p), ["Rechnung 2025 07 Juli.pdf"]);
    // The pattern has to fit the whole stem.
    let p = run(&["Rechnung 07 2025 extra.pdf"], rule, true);
    assert_eq!(p.problem(), Some(Problem::NoMatch));
    let p = run(&["x 13 2025.pdf"], rule, true);
    assert_eq!(p.problem(), Some(Problem::UnknownMonth));
    for bad in [
        "(.* => x",
        "abc",
        " => x",
        "(.*) =>",
        "(.*) => {g2}",
        "(.*) => {n",
    ] {
        assert!(run(&["a.txt"], bad, true).problem().is_some(), "{bad}");
    }
    // Numbers work in the regex mode, too.
    assert_eq!(
        news(&run(&["a.txt", "b.txt"], "(.) => {g1}{0n}{ext}", true)),
        ["a01.txt", "b02.txt"]
    );
}

#[test]
fn names_that_clash_are_marked() {
    let p = run(&["a.txt", "b.txt"], "same{ext}", false);
    assert_eq!(
        p.rows
            .iter()
            .filter(|r| r.problem == Some(Problem::Duplicate))
            .count(),
        2
    );
    assert!(!p.can_apply());
    for rule in ["x/{name}", "..", "."] {
        let p = run(&["a"], rule, false);
        assert_eq!(p.problem(), Some(Problem::NotAName), "{rule}");
    }
    // A file of the folder that is not in the job is never taken; one that is in the job may be.
    let existing: HashSet<String> = names(&["a", "b", "other"]).into_iter().collect();
    let p = plan(&items(&["a", "b"]), "{name}", false, "/d", &existing);
    assert!(!p.can_apply() && p.problem().is_none());
    let p = plan(&items(&["a"]), "other", false, "/d", &existing);
    assert_eq!(p.problem(), Some(Problem::Exists));
    let swap = plan(&items(&["a", "b"]), "(a|b) => {g1}x", true, "/d", &existing);
    assert_eq!(news(&swap), ["ax", "bx"]);
    let p = plan(&items(&["a", "b"]), "(.) => {g1}", true, "/d", &existing);
    assert!(p.problem().is_none());
}

#[test]
fn only_files_of_the_same_folder_clash() {
    let list = vec![
        Item {
            name: "a.txt".into(),
            dir: "/d".into(),
        },
        Item {
            name: "b.txt".into(),
            dir: "/d/sub".into(),
        },
    ];
    let p = plan(&list, "same{ext}", false, "/d", &HashSet::new());
    assert!(p.problem().is_none());
    let p = plan(&list, "{n}", false, "/d", &HashSet::new());
    assert_eq!(news(&p), ["1", "2"]);
}
