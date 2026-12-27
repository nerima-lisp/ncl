//! Line breaking for one outermost logical block (`CLHS` 22.2).
//!
//! The block body writes plain text into a buffer and records the layout
//! operators as [`Event`]s at character offsets. [`layout`] turns both into the
//! final text. It reads no Lisp object.

use ncl_object::{ObjectError, SizeLimit};

/// The kind of a conditional newline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NewlineKind {
    /// Break when the containing section does not fit on one line.
    Linear,
    /// Break when the next section does not fit on the line.
    Fill,
    /// Break like [`Self::Linear`], but only in miser style.
    Miser,
    /// Always break.
    Mandatory,
}

/// The column a tab is measured from and how it is counted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabKind {
    /// To a column counted from the start of the line.
    Line,
    /// To a column counted from the start of the section.
    Section,
    /// By a distance, then to a multiple counted from the start of the line.
    LineRelative,
    /// By a distance, then to a multiple counted from the start of the section.
    SectionRelative,
}

/// One layout operator, applied before the character at its offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// A logical block starts; `prefix` characters of prefix follow.
    Open {
        /// The number of prefix characters.
        prefix: usize,
        /// The prefix, when every line of the block repeats it.
        per_line: Option<String>,
    },
    /// The innermost logical block ends.
    Close,
    /// A conditional newline.
    Newline(NewlineKind),
    /// The indentation of the block changes for the lines that follow.
    Indent {
        /// Count from the current column, not from the start of the block.
        current: bool,
        /// The distance from that column.
        amount: i64,
    },
    /// Blanks up to a tab stop.
    Tab {
        /// What the stop is counted from.
        kind: TabKind,
        /// The first stop, or the distance of a relative tab.
        column: usize,
        /// The distance between the stops that follow.
        increment: usize,
    },
}

/// The output width limits of one layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// The column no line should pass.
    pub margin: usize,
    /// The width at which a block switches to miser style.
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
    /// What the output, blanks included, may take; absent for operators built
    /// outside a runtime.
    room: Option<SizeLimit>,
}

/// [`layout_within`] for operators whose blanks fit any heap.
#[cfg(test)]
pub fn layout(text: &[char], events: &[(usize, Event)], limits: Limits, column: usize) -> String {
    lay(text, events, limits, column, None).unwrap_or_default()
}

/// Lay out `text` under `events`, which are ordered by offset. The text starts
/// at column `column` of the output.
///
/// # Errors
///
/// Returns a storage error when the blanks the operators ask for do not fit
/// `room`.
pub fn layout_within(
    text: &[char],
    events: &[(usize, Event)],
    limits: Limits,
    column: usize,
    room: SizeLimit,
) -> Result<String, ObjectError> {
    lay(text, events, limits, column, Some(room))
}

fn lay(
    text: &[char],
    events: &[(usize, Event)],
    limits: Limits,
    column: usize,
    room: Option<SizeLimit>,
) -> Result<String, ObjectError> {
    let mut state = Layout {
        text,
        events,
        limits,
        out: String::new(),
        column,
        line: 0,
        blocks: Vec::new(),
        room,
    };
    let mut next = 0;
    for offset in 0..=text.len() {
        while let Some((position, event)) = events.get(next)
            && *position <= offset
        {
            state.apply(next, *position, event)?;
            next += 1;
        }
        if let Some(&character) = text.get(offset) {
            if character == '\n' {
                state.start_line()?;
            } else {
                state.push(character);
            }
        }
    }
    Ok(state.out)
}

impl Layout<'_> {
    fn push(&mut self, character: char) {
        self.out.push(character);
        self.column += 1;
    }

    fn blanks(&mut self, count: usize) -> Result<(), ObjectError> {
        if let Some(room) = self.room {
            room.admit(self.out.len().saturating_add(count), size_of::<u8>())?;
        }
        for _ in 0..count {
            self.push(' ');
        }
        Ok(())
    }

    fn pad_to(&mut self, column: usize) -> Result<(), ObjectError> {
        self.blanks(column.saturating_sub(self.column))
    }

    fn start_line(&mut self) -> Result<(), ObjectError> {
        self.out.push('\n');
        self.column = 0;
        self.line += 1;
        let prefixes: Vec<(usize, String)> = self
            .blocks
            .iter()
            .filter_map(|block| block.per_line.clone())
            .collect();
        for (column, prefix) in prefixes {
            self.pad_to(column)?;
            for character in prefix.chars() {
                self.push(character);
            }
        }
        Ok(())
    }

    fn apply(&mut self, index: usize, position: usize, event: &Event) -> Result<(), ObjectError> {
        match event {
            Event::Open { prefix, per_line } => {
                let start = self.column + prefix;
                let end = self.block_end(index);
                let broken = self.has_mandatory(index)
                    || !self.fits(
                        index,
                        position,
                        end,
                        self.sections(self.blocks.len(), start),
                    );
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
            Event::Newline(kind) => self.newline(index, position, *kind)?,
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
                self.blanks(width)?;
            }
        }
        Ok(())
    }

    fn newline(
        &mut self,
        index: usize,
        position: usize,
        kind: NewlineKind,
    ) -> Result<(), ObjectError> {
        let line = self.line;
        let Some(block) = self.blocks.last() else {
            return Ok(());
        };
        let miser_break = block.miser && block.broken;
        let broken = block.broken;
        let preceding_broke = block.section_line != line;
        let start_new_line = match kind {
            NewlineKind::Mandatory => true,
            NewlineKind::Linear => broken,
            NewlineKind::Miser => miser_break,
            NewlineKind::Fill => {
                miser_break || preceding_broke || {
                    // The new section belongs to the innermost block.
                    let outer = self.blocks.len().saturating_sub(1);
                    let sections = self.sections(outer, self.column);
                    !self.fits(index, position, self.section_end(index), sections)
                }
            }
        };
        if start_new_line {
            let trimmed = self.out.trim_end_matches(' ').len();
            self.out.truncate(trimmed);
            let indent = self.blocks.last().map_or(0, |block| block.indent);
            self.start_line()?;
            self.pad_to(indent)?;
        }
        let (line, column) = (self.line, self.column);
        if let Some(block) = self.blocks.last_mut() {
            block.section_line = line;
            block.section_column = column;
        }
        Ok(())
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

    /// The section columns of the `outer` outermost blocks, then `innermost`.
    fn sections(&self, outer: usize, innermost: usize) -> Vec<usize> {
        self.blocks
            .iter()
            .take(outer)
            .map(|block| block.section_column)
            .chain([innermost])
            .collect()
    }

    /// Whether the text from `from` to `to` fits on the current line, when
    /// `sections` holds the section column of each block open at `from`.
    fn fits(&self, index: usize, from: usize, to: usize, mut sections: Vec<usize>) -> bool {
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
                    } => {
                        let section = sections.last().copied().unwrap_or(0);
                        let width = tab_width(column, section, *kind, *target, *increment);
                        column = column.saturating_add(width);
                    }
                    Event::Open { prefix, .. } => sections.push(column + prefix),
                    Event::Close => {
                        sections.pop();
                    }
                    Event::Newline(_) => {
                        if let Some(section) = sections.last_mut() {
                            *section = column;
                        }
                    }
                    Event::Indent { .. } => {}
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
mod tests;
