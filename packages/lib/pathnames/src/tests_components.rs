use super::{Components, matches, star_captures, translate};

fn physical(text: &str) -> Components {
    Components::from_physical(text, None)
}

fn logical(text: &str) -> Components {
    Components::from_logical("host", text)
}

#[test]
fn star_captures_return_the_text_behind_each_star() {
    assert_eq!(
        star_captures("a*c*", "abbcd"),
        Some(vec!["bb".into(), "d".into()])
    );
    assert_eq!(star_captures("f?o", "foo"), Some(Vec::new()));
    assert_eq!(star_captures("*", ""), Some(vec![String::new()]));
    assert_eq!(star_captures("a", "ab"), None);
    assert_eq!(star_captures("ab", "a"), None);
    assert_eq!(star_captures("b", "a"), None);
}

#[test]
fn a_missing_wildcard_component_matches_anything() {
    assert!(matches(&physical("/a/b.lisp"), &physical("b")));
    assert!(matches(&physical("/a/b.lisp"), &physical("/a/*.lisp")));
    assert!(!matches(&physical("/a/b.lisp"), &physical("/c/*.lisp")));
    assert!(!matches(&physical("/a/b.lisp"), &physical("a/*.lisp")));
    assert!(!matches(&physical("/a/*"), &physical("/a/foo")));
    assert!(matches(&physical("/x/y/z"), &physical("/**/z")));
    assert!(matches(&physical("/x/y/z"), &physical("/*/y/z")));
    assert!(!matches(&physical("/x"), &physical("/x/*/")));
}

#[test]
fn hosts_and_versions_restrict_a_match() {
    assert!(matches(&logical("foo.lsp"), &logical("*.lsp")));
    assert!(!matches(&physical("/foo.lsp"), &logical("*.lsp")));
    assert!(matches(&logical("a.b.newest"), &logical("a.b.*")));
    assert!(matches(&logical("a.b"), &logical("a.b.newest")));
    assert!(!matches(&logical("a.b.1"), &logical("a.b.2")));
}

#[test]
fn a_logical_source_translates_to_a_lowercase_physical_pathname() {
    let translated = translate(
        &logical("Dir;File.Txt"),
        &logical("**;*.*.*"),
        &physical("/root/**/sandbox/"),
    )
    .map(|result| result.physical_namestring());
    assert_eq!(translated.as_deref(), Some("/root/dir/sandbox/file.txt"));
}

#[test]
fn translation_fills_stars_from_the_matched_source() {
    let translated = translate(
        &physical("/a/x/foobar.lisp"),
        &physical("/a/*/foo*.lisp"),
        &physical("/b/*/new-*.fasl"),
    )
    .map(|result| result.physical_namestring());
    assert_eq!(translated.as_deref(), Some("/b/x/new-bar.fasl"));
    assert_eq!(
        translate(&physical("/a/b"), &physical("/c/*"), &physical("/d/*")),
        None
    );
}

#[test]
fn a_target_without_a_directory_keeps_the_source_directory() {
    let translated = translate(&physical("a/b.c"), &physical("*.*"), &physical("z"))
        .map(|result| result.physical_namestring());
    assert_eq!(translated.as_deref(), Some("a/z.c"));
}

#[test]
fn logical_namestrings_round_trip() {
    for text in ["a;b;c.d.3", ";a;c", "c"] {
        assert_eq!(
            logical(text).logical_namestring("HOST"),
            format!("HOST:{}", text.to_ascii_uppercase())
        );
    }
}
