//! Line breaking for one outermost logical block (`CLHS` 22.2).
//!
//! The block body writes plain text into a buffer and records the layout
//! operators as [`Event`]s at character offsets. [`layout`] turns both into the
//! final text. It reads no Lisp object.

/// The kind of a conditional newline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NewlineKind {
    Linear,
    Fill,
    Miser,
    Mandatory,
}

/// The column a tab is measured from and how it is counted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabKind {
    Line,
    Section,
    LineRelative,
    SectionRelative,
}

/// One layout operator, applied before the character at its offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// A logical block starts; `prefix` characters of prefix follow.
    Open {
        prefix: usize,
        per_line: Option<String>,
    },
    Close,
    Newline(NewlineKind),
    Indent {
        current: bool,
        amount: i64,
    },
    Tab {
        kind: TabKind,
        column: usize,
        increment: usize,
    },
}

/// The output width limits of one layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub margin: usize,
    pub miser: Option<usize>,
}

struct Block {
    start: usize,
    indent: usize,
    per_line: Option<(usize, String)>,
    /// The containing section does not fit on one line.
    broken: bool,
    miser: bool,
    /// The line and column on which the current section of this block began.
    section_line: usize,
    section_column: usize,
}

struct Layout<'a> {
    text: &'a [char],
    events: &'a [(usize, Event)],
    limits: Limits,
    out: String,
    column: usize,
    line: usize,
    blocks: Vec<Block>,
}

/// Lay out `text` under `events`, which are ordered by offset. The text starts
/// at column `column` of the output.
pub fn layout(text: &[char], events: &[(usize, Event)], limits: Limits, column: usize) -> String {
    let mut state = Layout {
        text,
        events,
        limits,
        out: String::new(),
        column,
        line: 0,
        blocks: Vec::new(),
    };
    let mut next = 0;
    for offset in 0..=text.len() {
        while let Some((position, event)) = events.get(next)
            && *position <= offset
        {
            state.apply(next, *position, event);
            next += 1;
        }
        if let Some(&character) = text.get(offset) {
            if character == '\n' {
                state.literal_newline();
            } else {
                state.push(character);
            }
        }
    }
    state.out
}

impl Layout<'_> {
    fn push(&mut self, character: char) {
        self.out.push(character);
        self.column += 1;
    }

    fn pad_to(&mut self, column: usize) {
        while self.column < column {
            self.push(' ');
        }
    }

    fn start_line(&mut self) {
        self.out.push('\n');
        self.column = 0;
        self.line += 1;
        let prefixes: Vec<(usize, String)> = self
            .blocks
            .iter()
            .filter_map(|block| block.per_line.clone())
            .collect();
        for (column, prefix) in prefixes {
            self.pad_to(column);
            for character in prefix.chars() {
                self.push(character);
            }
        }
    }

    fn literal_newline(&mut self) {
        self.start_line();
    }

    fn apply(&mut self, index: usize, position: usize, event: &Event) {
        match event {
            Event::Open { prefix, per_line } => {
                let start = self.column + prefix;
                let end = self.block_end(index);
                let broken = self.has_mandatory(index) || !self.fits(index, position, end, start);
                let miser = self
                    .limits
                    .miser
                    .is_some_and(|width| start >= self.limits.margin.saturating_sub(width));
                let per_line = per_line.clone().map(|prefix| (self.column, prefix));
                self.blocks.push(Block {
                    start,
                    indent: start,
                    per_line,
                    broken,
                    miser,
                    section_line: self.line,
                    section_column: start,
                });
            }
            Event::Close => {
                self.blocks.pop();
            }
            Event::Newline(kind) => self.newline(index, position, *kind),
            Event::Indent { current, amount } => {
                let column = self.column;
                if let Some(block) = self.blocks.last_mut()
                    && !block.miser
                {
                    let base = if *current { column } else { block.start };
                    let amount_abs = usize::try_from(amount.unsigned_abs()).unwrap_or(0);
                    block.indent = if *amount < 0 {
                        base.saturating_sub(amount_abs)
                    } else {
                        base.saturating_add(amount_abs)
                    };
                }
            }
            Event::Tab {
                kind,
                column,
                increment,
            } => {
                let section = self.blocks.last().map_or(0, |block| block.section_column);
                let width = tab_width(self.column, section, *kind, *column, *increment);
                for _ in 0..width {
                    self.push(' ');
                }
            }
        }
    }

    fn newline(&mut self, index: usize, position: usize, kind: NewlineKind) {
        let line = self.line;
        let Some(block) = self.blocks.last() else {
            return;
        };
        let miser_break = block.miser && block.broken;
        let broken = block.broken;
        let preceding_broke = block.section_line != line;
        let start_new_line = match kind {
            NewlineKind::Mandatory => true,
            NewlineKind::Linear => broken,
            NewlineKind::Miser => miser_break,
            NewlineKind::Fill => {
                miser_break
                    || preceding_broke
                    || !self.fits(index, position, self.section_end(index), self.column)
            }
        };
        if start_new_line {
            let trimmed = self.out.trim_end_matches(' ').len();
            self.out.truncate(trimmed);
            let indent = self.blocks.last().map_or(0, |block| block.indent);
            self.start_line();
            self.pad_to(indent);
        }
        let (line, column) = (self.line, self.column);
        if let Some(block) = self.blocks.last_mut() {
            block.section_line = line;
            block.section_column = column;
        }
    }

    /// The offset of the first newline after event `index` that is not inside
    /// a block opened after it.
    fn section_end(&self, index: usize) -> usize {
        self.newline_offset(index, 0)
    }

    /// The offset of the first newline after the block opened at `index` closes.
    fn block_end(&self, index: usize) -> usize {
        self.newline_offset(index, 1)
    }

    fn newline_offset(&self, index: usize, mut depth: usize) -> usize {
        for (position, event) in self.events.iter().skip(index + 1) {
            match event {
                Event::Open { .. } => depth += 1,
                Event::Close => depth = depth.saturating_sub(1),
                Event::Newline(_) if depth == 0 => return *position,
                Event::Newline(_) | Event::Indent { .. } | Event::Tab { .. } => {}
            }
        }
        self.text.len()
    }

    /// Whether the block opened at `index` contains a mandatory newline.
    fn has_mandatory(&self, index: usize) -> bool {
        let mut depth = 0_usize;
        for (_, event) in self.events.iter().skip(index + 1) {
            match event {
                Event::Open { .. } => depth += 1,
                Event::Close if depth == 0 => break,
                Event::Close => depth -= 1,
                Event::Newline(NewlineKind::Mandatory) => return true,
                Event::Newline(_) | Event::Indent { .. } | Event::Tab { .. } => {}
            }
        }
        false
    }

    /// Whether the text from `from` to `to` fits on the current line, when its
    /// first section starts at column `section`.
    fn fits(&self, index: usize, from: usize, to: usize, mut section: usize) -> bool {
        let mut column = self.column;
        let mut events = self.events.iter().skip(index + 1).peekable();
        for offset in from..to {
            while let Some((position, event)) = events.peek()
                && *position <= offset
            {
                match event {
                    Event::Newline(NewlineKind::Mandatory) => return false,
                    Event::Tab {
                        kind,
                        column: target,
                        increment,
                    } => column += tab_width(column, section, *kind, *target, *increment),
                    Event::Open { prefix, .. } => section = column + prefix,
                    Event::Newline(_) => section = column,
                    Event::Close | Event::Indent { .. } => {}
                }
                events.next();
            }
            match self.text.get(offset) {
                Some('\n') => return false,
                Some(_) => column += 1,
                None => {}
            }
        }
        column <= self.limits.margin
    }
}

/// The blanks a tab writes at `column` in a section that starts at `section`.
fn tab_width(
    column: usize,
    section: usize,
    kind: TabKind,
    target: usize,
    increment: usize,
) -> usize {
    let (origin, relative) = match kind {
        TabKind::Line => (0, false),
        TabKind::Section => (section, false),
        TabKind::LineRelative => (0, true),
        TabKind::SectionRelative => (section, true),
    };
    let column = column.saturating_sub(origin);
    if relative {
        let goal = column.saturating_add(target);
        let goal = goal
            .checked_next_multiple_of(increment.max(1))
            .unwrap_or(goal);
        goal - column
    } else if column < target {
        target - column
    } else if increment == 0 {
        0
    } else {
        increment - (column - target) % increment
    }
}

#[cfg(test)]
mod tests {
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
}
