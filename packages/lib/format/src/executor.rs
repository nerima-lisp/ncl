//! Shared execution state and control traversal.

use ncl_object::{
    Bignum, ObjectError, ObjectRef, Runtime, SizeLimit, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object,
};
use ncl_printer::{
    CharSink, LayoutEvent, LayoutText, NewlineKind, PrintError, PrintOptions, StringSink, write,
};

use crate::model::{ControlPart, Directive, DirectiveKind, FormatControl, Parameter};
use crate::parser::ParseErrorKind;

/// A FORMAT failure retains its location and typed cause.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatError {
    pub position: usize,
    pub directive: Option<char>,
    pub kind: FormatErrorKind,
}

/// The reason a FORMAT directive could not be executed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FormatErrorKind {
    Parse(ParseErrorKind),
    MissingArgument,
    WrongArgumentType,
    InvalidParameter,
    InvalidDirectiveUse,
    ImproperList,
    /// The value stands where a directive needs a list or the rest of one.
    NotAList(Word),
    /// The list of a logical block continues in a part with a `*print-circle*`
    /// label, which ends the block. No entry point reports this.
    LabelledTail,
    Print(PrintError),
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ResolvedParameter {
    Integer(i64),
    Character(char),
    Unsupplied,
}

impl FormatError {
    pub(crate) const fn at(directive: &Directive, kind: FormatErrorKind) -> Self {
        Self {
            position: directive.position,
            directive: Some(directive.kind.character()),
            kind,
        }
    }

    pub(crate) const fn new(
        position: usize,
        directive: Option<char>,
        kind: FormatErrorKind,
    ) -> Self {
        Self {
            position,
            directive,
            kind,
        }
    }
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "format error at offset {}", self.position)?;
        if let Some(directive) = self.directive {
            write!(formatter, " (~{directive})")?;
        }
        write!(formatter, ": {:?}", self.kind)
    }
}

impl std::error::Error for FormatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            FormatErrorKind::Print(error) => Some(error),
            FormatErrorKind::Parse(_)
            | FormatErrorKind::MissingArgument
            | FormatErrorKind::WrongArgumentType
            | FormatErrorKind::InvalidParameter
            | FormatErrorKind::InvalidDirectiveUse
            | FormatErrorKind::ImproperList
            | FormatErrorKind::NotAList(_)
            | FormatErrorKind::LabelledTail => None,
        }
    }
}

/// The bytes one output character takes in the buffers of this crate.
const CHARACTER_BYTES: usize = size_of::<char>();

/// `count` copies of `character`, when `room` admits them.
pub fn repeated(
    room: SizeLimit,
    character: char,
    count: usize,
    directive: &Directive,
) -> Result<String, FormatError> {
    let count = room
        .admit(count, CHARACTER_BYTES)
        .map_err(|error| storage(directive, error))?;
    Ok(std::iter::repeat_n(character, count.get()).collect())
}

fn storage(directive: &Directive, error: ObjectError) -> FormatError {
    FormatError::at(directive, FormatErrorKind::Print(PrintError::Object(error)))
}

/// Execution may escape the current enclosing control construct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Flow {
    Continue,
    Escape,
    EscapeIterations,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlFrame {
    Iteration {
        colon: bool,
        at_sign: bool,
        last_sublist: bool,
    },
    LogicalBlock,
    Justification,
}

pub struct ExecutionState<'a> {
    pub(crate) arguments: &'a [Word],
    pub(crate) index: usize,
    /// The last argument is the labelled rest of a logical block's list.
    pub(crate) labelled_tail: bool,
    pub(crate) frames: Vec<ControlFrame>,
    pub(crate) ctx: &'a mut ThreadContext,
    pub(crate) runtime: &'a Runtime,
}

impl ExecutionState<'_> {
    pub const fn remaining(&self) -> usize {
        self.arguments.len().saturating_sub(self.index)
    }

    /// The dynamic printer control variables with `*print-escape*` bound as a
    /// directive requires; only `~S` and `~W` keep `*print-readably*`.
    pub(crate) fn print_options(&mut self, escape: bool) -> PrintOptions {
        let options = PrintOptions::from_specials(self.ctx, self.runtime).with_escape(escape);
        if escape {
            options
        } else {
            options.with_readably(false)
        }
    }

    pub(crate) fn take_argument(&mut self, directive: &Directive) -> Result<Word, FormatError> {
        if self.labelled_tail && self.remaining() == 1 {
            return Err(FormatError::at(directive, FormatErrorKind::LabelledTail));
        }
        let value = self
            .arguments
            .get(self.index)
            .copied()
            .ok_or_else(|| FormatError::at(directive, FormatErrorKind::MissingArgument))?;
        self.index += 1;
        Ok(value)
    }

    pub(crate) fn parameters(
        &mut self,
        directive: &Directive,
    ) -> Result<Vec<ResolvedParameter>, FormatError> {
        let mut parameters = Vec::with_capacity(directive.parameters.len());
        for parameter in &directive.parameters {
            parameters.push(match parameter {
                Parameter::Relative => {
                    let value = self.take_argument(directive)?;
                    if value == Word::NIL {
                        ResolvedParameter::Unsupplied
                    } else {
                        let object = classify_object(self.ctx, value);
                        if let ObjectRef::Character(codepoint) = object {
                            let character = char::from_u32(codepoint).ok_or_else(|| {
                                FormatError::at(directive, FormatErrorKind::WrongArgumentType)
                            })?;
                            ResolvedParameter::Character(character)
                        } else if let ObjectRef::Fixnum(integer) = object {
                            ResolvedParameter::Integer(integer)
                        } else if let ObjectRef::Bignum(word) = object {
                            ResolvedParameter::Integer(
                                bignum_integer_value(self.ctx, Bignum::from_word(word))
                                    .ok_or_else(|| {
                                        FormatError::at(
                                            directive,
                                            FormatErrorKind::InvalidParameter,
                                        )
                                    })?,
                            )
                        } else {
                            return Err(FormatError::at(
                                directive,
                                FormatErrorKind::WrongArgumentType,
                            ));
                        }
                    }
                }
                Parameter::Remaining => {
                    let remaining = i64::try_from(self.remaining()).map_err(|_| {
                        FormatError::at(directive, FormatErrorKind::InvalidParameter)
                    })?;
                    ResolvedParameter::Integer(remaining)
                }
                Parameter::Integer(value) => ResolvedParameter::Integer(*value),
                Parameter::Character(value) => ResolvedParameter::Character(*value),
                Parameter::Unsupplied => ResolvedParameter::Unsupplied,
            });
        }
        Ok(parameters)
    }
}

pub struct FormatOutput<'a> {
    sink: &'a mut dyn CharSink,
    pub(crate) column: usize,
    pub(crate) line_start: bool,
    /// The text of the enclosing logical block, which takes the output in
    /// place of the sink until the block ends.
    pub(crate) recording: Option<LayoutText>,
    /// Blanks in literal text allow a fill-style line break after them.
    pub(crate) fill: bool,
    /// What the characters written here may take.
    limit: SizeLimit,
    pub(crate) written: usize,
}

impl FormatOutput<'_> {
    pub(crate) fn new(sink: &mut dyn CharSink, limit: SizeLimit) -> FormatOutput<'_> {
        FormatOutput {
            sink,
            column: 0,
            line_start: true,
            recording: None,
            fill: false,
            limit,
            written: 0,
        }
    }

    /// The part of the limit that the text written so far leaves.
    pub(crate) const fn room(&self) -> SizeLimit {
        self.limit
            .less(self.written.saturating_mul(CHARACTER_BYTES))
    }

    /// Write `count` copies of `character`, refusing them all when they do not fit.
    pub(crate) fn write_repeated(
        &mut self,
        character: char,
        count: usize,
    ) -> Result<(), FormatError> {
        let count = self.room().admit(count, CHARACTER_BYTES).map_err(|error| {
            FormatError::new(0, None, FormatErrorKind::Print(PrintError::Object(error)))
        })?;
        for _ in 0..count.get() {
            self.write_char(character)?;
        }
        Ok(())
    }

    pub(crate) fn write_char(&mut self, character: char) -> Result<(), FormatError> {
        self.room().admit(1, CHARACTER_BYTES).map_err(|error| {
            FormatError::new(0, None, FormatErrorKind::Print(PrintError::Object(error)))
        })?;
        if let Some(recording) = &mut self.recording {
            recording.push_char(character);
        } else {
            self.sink
                .write_char(character)
                .map_err(|error| FormatError::new(0, None, FormatErrorKind::Print(error)))?;
        }
        self.track(character);
        Ok(())
    }

    pub(crate) fn write_str(&mut self, text: &str) -> Result<(), FormatError> {
        for character in text.chars() {
            self.write_char(character)?;
        }
        Ok(())
    }

    /// Write text that a Lisp function produced, with its layout operators.
    pub(crate) fn write_captured(&mut self, text: LayoutText) -> Result<(), FormatError> {
        let Some(recording) = &mut self.recording else {
            return text
                .characters()
                .iter()
                .try_for_each(|character| self.write_char(*character));
        };
        let (mut column, mut line_start) = (self.column, self.line_start);
        for character in text.characters() {
            line_start = *character == '\n';
            column = if line_start {
                0
            } else {
                column.saturating_add(1)
            };
        }
        self.written = self.written.saturating_add(text.characters().len());
        recording.append(text);
        self.column = column;
        self.line_start = line_start;
        Ok(())
    }

    /// Write the literal text of a control string. In a fill-style body a line
    /// may break after each group of blanks, except for a group that `skip_first`
    /// excludes because it starts the text after a `~Newline` directive.
    fn write_literal(&mut self, text: &str, skip_first: bool) -> Result<(), FormatError> {
        let Some(recording) = self.recording.as_mut().filter(|_| self.fill) else {
            return self.write_str(text);
        };
        let mut recorded = LayoutText::new();
        let mut allowed = !skip_first;
        let mut in_blanks = false;
        for character in text.chars() {
            if character == ' ' {
                in_blanks = true;
            } else {
                if in_blanks && allowed {
                    recorded.push_event(LayoutEvent::Newline(NewlineKind::Fill));
                }
                in_blanks = false;
                allowed = true;
            }
            recorded.push_char(character);
        }
        if in_blanks && allowed {
            recorded.push_event(LayoutEvent::Newline(NewlineKind::Fill));
        }
        recording.append(recorded);
        for character in text.chars() {
            self.track(character);
        }
        Ok(())
    }

    /// Record a layout operator; outside a logical block it has no effect.
    pub(crate) fn record(&mut self, event: LayoutEvent) {
        if let Some(recording) = &mut self.recording {
            recording.push_event(event);
        }
    }

    pub(crate) fn print(
        &mut self,
        state: &mut ExecutionState<'_>,
        value: Word,
        options: &PrintOptions,
        directive: &Directive,
    ) -> Result<(), FormatError> {
        let rendered = Self::render(state, value, options, directive)?;
        self.write_str(&rendered)
            .map_err(|error| FormatError::at(directive, error.kind))
    }

    pub(crate) fn render(
        state: &mut ExecutionState<'_>,
        value: Word,
        options: &PrintOptions,
        directive: &Directive,
    ) -> Result<String, FormatError> {
        let mut sink = StringSink::new();
        write(state.ctx, state.runtime, value, &mut sink, options)
            .map_err(|error| FormatError::at(directive, FormatErrorKind::Print(error)))?;
        Ok(sink.into_string())
    }

    const fn track(&mut self, character: char) {
        self.written = self.written.saturating_add(1);
        if character == '\n' {
            self.column = 0;
            self.line_start = true;
        } else {
            self.column = self.column.saturating_add(1);
            self.line_start = false;
        }
    }
}

/// Execute a parsed control string and return the number of consumed arguments.
///
/// # Errors
///
/// Returns a located, typed error when a directive cannot consume or print its
/// arguments.
pub fn execute(
    control: &FormatControl,
    arguments: &[Word],
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sink: &mut dyn CharSink,
) -> Result<usize, FormatError> {
    run(
        control,
        arguments,
        ctx,
        runtime,
        &mut FormatOutput::new(sink, SizeLimit::of(runtime)),
    )
}

/// Execute a parsed control string inside a logical block that the caller lays
/// out, and return the text with the number of consumed arguments.
pub fn execute_recorded(
    control: &FormatControl,
    arguments: &[Word],
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(LayoutText, usize), FormatError> {
    let mut sink = StringSink::new();
    let mut output = FormatOutput::new(&mut sink, SizeLimit::of(runtime));
    output.recording = Some(LayoutText::new());
    let consumed = run(control, arguments, ctx, runtime, &mut output)?;
    Ok((output.recording.take().unwrap_or_default(), consumed))
}

fn run(
    control: &FormatControl,
    arguments: &[Word],
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    output: &mut FormatOutput<'_>,
) -> Result<usize, FormatError> {
    let mut state = ExecutionState {
        arguments,
        index: 0,
        labelled_tail: false,
        frames: Vec::new(),
        ctx,
        runtime,
    };
    let _ = execute_control(&mut state, control, output)?;
    Ok(state.index)
}

/// Execute a control string that a directive took from the arguments. The
/// enclosing fill-style body does not contain its blanks.
pub fn execute_argument_control(
    state: &mut ExecutionState<'_>,
    control: &FormatControl,
    output: &mut FormatOutput<'_>,
) -> Result<Flow, FormatError> {
    let fill = std::mem::replace(&mut output.fill, false);
    let flow = execute_control(state, control, output);
    output.fill = fill;
    flow
}

pub fn execute_control(
    state: &mut ExecutionState<'_>,
    control: &FormatControl,
    output: &mut FormatOutput<'_>,
) -> Result<Flow, FormatError> {
    let mut after_newline = false;
    for part in &control.parts {
        match part {
            ControlPart::Literal(text) => output.write_literal(text, after_newline)?,
            ControlPart::Directive(directive) => {
                after_newline = directive.kind == DirectiveKind::Newline;
                let flow = crate::dispatch::execute_directive(state, directive, output)
                    .map_err(|error| locate_output_error(error, directive))?;
                if flow != Flow::Continue {
                    return Ok(flow);
                }
            }
        }
    }
    Ok(Flow::Continue)
}

fn locate_output_error(error: FormatError, directive: &Directive) -> FormatError {
    if error.directive.is_none() && matches!(&error.kind, FormatErrorKind::Print(_)) {
        FormatError::at(directive, error.kind)
    } else {
        error
    }
}

pub fn bignum_integer_value(ctx: &ThreadContext, bignum: Bignum) -> Option<i64> {
    let mut limbs = bignum_limbs(ctx, bignum).ok()?.into_iter();
    let low = limbs.next().unwrap_or_default();
    let high = limbs.next().unwrap_or_default();
    if limbs.any(|limb| limb != 0) {
        return None;
    }
    let magnitude = u64::from(low) | (u64::from(high) << 32);
    if bignum_sign(ctx, bignum).ok()? {
        if magnitude == 1_u64 << 63 {
            Some(i64::MIN)
        } else {
            i64::try_from(magnitude).ok()?.checked_neg()
        }
    } else {
        i64::try_from(magnitude).ok()
    }
}
