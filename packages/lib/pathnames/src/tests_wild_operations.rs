use super::enough;
use crate::components::Components;

fn physical(text: &str) -> Components {
    Components::from_physical(text, None)
}

#[test]
fn enough_drops_only_the_directory_the_defaults_supply() {
    let defaults = physical("/home/u/");
    assert_eq!(enough(&physical("/home/u/a/b.c"), &defaults), "a/b.c");
    assert_eq!(enough(&physical("/etc/b"), &defaults), "/etc/b");
    assert_eq!(enough(&physical("b.c"), &defaults), "b.c");
}

#[test]
fn enough_keeps_a_logical_namestring_whole() {
    let logical = Components::from_logical("host", "a;b");
    assert_eq!(enough(&logical, &physical("/home/u/")), "HOST:A;B");
}
