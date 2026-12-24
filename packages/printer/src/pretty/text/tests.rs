use super::{Event, LayoutText, Limits};
use crate::pretty::layout::NewlineKind;

fn block(prefix: &str, body: &str, per_line: bool) -> LayoutText {
    let mut text = LayoutText::new();
    text.push_event(Event::Open {
        prefix: prefix.chars().count(),
        per_line: per_line.then(|| prefix.to_owned()),
    });
    for character in prefix.chars() {
        text.push_char(character);
    }
    for character in body.chars() {
        if character == '|' {
            text.push_event(Event::Newline(NewlineKind::Mandatory));
        } else {
            text.push_char(character);
        }
    }
    text.push_event(Event::Close);
    text
}

const LIMITS: Limits = Limits {
    margin: 80,
    miser: None,
};

#[test]
fn a_block_starts_at_the_given_column() {
    assert_eq!(block("(", "a|b", false).lay_out(LIMITS, 2), "(a\n   b");
}

#[test]
fn append_shifts_the_operators_of_the_appended_text() {
    let mut text = block("", "ab|c", false);
    text.append(block("", "d|e", false));
    assert_eq!(text.lay_out(LIMITS, 0), "ab\ncd\n e");
}

#[test]
fn map_characters_moves_operators_with_their_text() {
    let widened = block("\u{df}", "\u{df}|a", true).map_characters(|character| {
        if character == '\u{df}' {
            "SS".to_owned()
        } else {
            character.to_string()
        }
    });
    assert_eq!(widened, block("SS", "SS|a", true));
    assert_eq!(widened.lay_out(LIMITS, 0), "SSSS\nSSa");
}

#[test]
fn map_characters_can_remove_text() {
    let emptied = block("(", "a|b", false).map_characters(|_| String::new());
    assert_eq!(emptied, block("", "|", false));
}
