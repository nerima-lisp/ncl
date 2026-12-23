use super::{Event, Limits, NewlineKind, TabKind, layout};

const WIDE: Limits = Limits {
    margin: 80,
    miser: None,
};

const fn open() -> Event {
    Event::Open {
        prefix: 0,
        per_line: None,
    }
}

const fn tab(kind: TabKind, column: usize, increment: usize) -> Event {
    Event::Tab {
        kind,
        column,
        increment,
    }
}

fn run(text: &str, events: &[(usize, Event)], limits: Limits) -> String {
    let text = text.chars().collect::<Vec<_>>();
    layout(&text, events, limits, 0)
}

#[test]
fn a_newline_outside_a_block_is_ignored() {
    let events = [(1, Event::Newline(NewlineKind::Mandatory))];
    assert_eq!(run("ab", &events, WIDE), "ab");
}

#[test]
fn a_mandatory_newline_breaks_the_linear_newlines_of_its_block() {
    let events = [
        (0, open()),
        (1, Event::Newline(NewlineKind::Linear)),
        (2, Event::Newline(NewlineKind::Mandatory)),
        (2, Event::Close),
    ];
    assert_eq!(run("ab", &events, WIDE), "a\nb\n");
}

#[test]
fn a_fill_section_must_fit_with_its_trailing_space() {
    let narrow = Limits {
        margin: 7,
        miser: None,
    };
    let fill = Event::Newline(NewlineKind::Fill);
    let events = [
        (0, open()),
        (2, fill.clone()),
        (4, fill.clone()),
        (6, fill.clone()),
        (8, fill),
        (8, Event::Close),
    ];
    assert_eq!(run("A A A A ", &events, narrow), "A A A\nA ");
}

#[test]
fn tabs_count_from_the_section_and_stop_without_an_increment() {
    let section = [
        (
            2,
            Event::Open {
                prefix: 0,
                per_line: None,
            },
        ),
        (3, tab(TabKind::Section, 3, 1)),
    ];
    assert_eq!(run("abcd", &section, WIDE), "abc  d");
    let past = [(2, tab(TabKind::Line, 1, 0))];
    assert_eq!(run("abc", &past, WIDE), "abc");
    let repeat = [(2, tab(TabKind::Line, 1, 4))];
    assert_eq!(run("abc", &repeat, WIDE), "ab   c");
}

#[test]
fn a_section_tab_counts_from_the_last_conditional_newline() {
    let events = [
        (0, open()),
        (3, Event::Newline(NewlineKind::Linear)),
        (4, tab(TabKind::Section, 4, 1)),
        (5, Event::Close),
    ];
    assert_eq!(run("aaabc", &events, WIDE), "aaab   c");
}

#[test]
fn a_fit_check_restores_the_section_of_the_block_after_a_nested_one() {
    let events = [
        (0, open()),
        (1, Event::Newline(NewlineKind::Linear)),
        (4, open()),
        (5, Event::Close),
        (5, tab(TabKind::Section, 8, 1)),
        (6, Event::Close),
    ];
    let narrow = Limits {
        margin: 10,
        miser: None,
    };
    assert_eq!(run("aaaabc", &events, narrow), "aaaab    c");
}

#[test]
fn a_block_starts_at_the_column_of_the_stream() {
    let events = [
        (0, open()),
        (1, Event::Newline(NewlineKind::Mandatory)),
        (2, Event::Close),
    ];
    let text = ['a', 'b'];
    assert_eq!(layout(&text, &events, WIDE, 3), "a\n   b");
}

#[test]
fn a_negative_indentation_stops_at_the_left_edge() {
    let events = [
        (0, open()),
        (
            1,
            Event::Indent {
                current: false,
                amount: -5,
            },
        ),
        (1, Event::Newline(NewlineKind::Mandatory)),
        (2, Event::Close),
    ];
    assert_eq!(run("ab", &events, WIDE), "a\nb");
}

#[test]
fn a_fit_check_sees_tabs_nested_blocks_and_literal_newlines() {
    let narrow = Limits {
        margin: 6,
        miser: None,
    };
    let events = [
        (0, open()),
        (2, Event::Newline(NewlineKind::Fill)),
        (3, tab(TabKind::Line, 8, 1)),
        (3, open()),
        (4, Event::Close),
        (4, Event::Close),
    ];
    assert_eq!(run("a bc", &events, narrow), "a\nb       c");
    let literal = [
        (0, open()),
        (2, Event::Newline(NewlineKind::Fill)),
        (4, Event::Close),
    ];
    assert_eq!(run("a \nb", &literal, narrow), "a\n\nb");
}
