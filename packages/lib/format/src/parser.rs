//! Parser for the recursive FORMAT control language.

use crate::model::{
    ControlPart, ControlSegment, Directive, DirectiveBody, DirectiveKind, DirectiveModifiers,
    FormatControl, Parameter, Terminator, TerminatorKind,
};

mod header;

use header::Header;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseError {
    pub offset: usize,
    pub directive: Option<char>,
    pub kind: ParseErrorKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseErrorKind {
    UnterminatedDirective,
    InvalidParameter,
    MissingDirective,
    UnknownDirective,
    UnexpectedTerminator,
    UnterminatedConstruct { expected: char },
    UnterminatedFunctionName,
    NestingLimit,
}

const MAX_NESTING: usize = 64;

/// Parse a FORMAT control string into a recursive directive sequence.
///
/// # Errors
///
/// Returns a character offset, directive character when available, and a
/// typed reason for malformed or incomplete control syntax.
pub fn parse(control: &str) -> Result<FormatControl, ParseError> {
    let mut parser = Parser {
        characters: control.chars().collect(),
        index: 0,
        depth: 0,
    };
    let parsed = parser.parse_parts(Boundary {
        terminator: None,
        allow_separator: false,
    })?;
    let mut control = FormatControl {
        parts: parsed.parts,
    };
    let string_uses_layout = uses_layout(&control);
    mark_layout_conflicts(&mut control, string_uses_layout);
    Ok(control)
}

/// Whether `control` holds, at any depth, a directive that drives the pretty
/// printer: `~W`, `~_`, `~I`, `~:T`, or `~<...~:>`.
fn uses_layout(control: &FormatControl) -> bool {
    control.parts.iter().any(|part| {
        let ControlPart::Directive(directive) = part else {
            return false;
        };
        is_layout(directive)
            || match &directive.body {
                DirectiveBody::None => false,
                DirectiveBody::Sequence(body) => uses_layout(body),
                DirectiveBody::Clauses(segments) => {
                    segments.iter().any(|segment| uses_layout(&segment.control))
                }
            }
    })
}

const fn is_layout(directive: &Directive) -> bool {
    match directive.kind {
        DirectiveKind::W
        | DirectiveKind::Underscore
        | DirectiveKind::Indent
        | DirectiveKind::LogicalBlock => true,
        DirectiveKind::Tab => directive.colon,
        DirectiveKind::A
        | DirectiveKind::S
        | DirectiveKind::C
        | DirectiveKind::R
        | DirectiveKind::D
        | DirectiveKind::B
        | DirectiveKind::O
        | DirectiveKind::X
        | DirectiveKind::F
        | DirectiveKind::E
        | DirectiveKind::G
        | DirectiveKind::Dollar
        | DirectiveKind::Percent
        | DirectiveKind::Ampersand
        | DirectiveKind::Bar
        | DirectiveKind::Tilde
        | DirectiveKind::Newline
        | DirectiveKind::Star
        | DirectiveKind::Conditional
        | DirectiveKind::Iteration
        | DirectiveKind::Recursive
        | DirectiveKind::CaseConversion
        | DirectiveKind::Justification
        | DirectiveKind::Slash
        | DirectiveKind::Plural
        | DirectiveKind::UpArrow => false,
    }
}

/// A justification conflicts when a layout directive is nested in it, or when
/// it has a `~:;` clause and the control string uses one anywhere.
fn mark_layout_conflicts(control: &mut FormatControl, string_uses_layout: bool) {
    for part in &mut control.parts {
        let ControlPart::Directive(directive) = part else {
            continue;
        };
        match &mut directive.body {
            DirectiveBody::None => {}
            DirectiveBody::Sequence(body) => mark_layout_conflicts(body, string_uses_layout),
            DirectiveBody::Clauses(segments) => {
                for segment in &mut *segments {
                    mark_layout_conflicts(&mut segment.control, string_uses_layout);
                }
                if directive.kind == DirectiveKind::Justification {
                    let overflow_clause = segments
                        .get(1)
                        .and_then(|segment| segment.separator.as_ref())
                        .is_some_and(|separator| separator.colon);
                    directive.layout_conflict = (overflow_clause && string_uses_layout)
                        || segments.iter().any(|segment| uses_layout(&segment.control));
                }
            }
        }
    }
}

struct Parser {
    characters: Vec<char>,
    index: usize,
    depth: usize,
}

struct ParsedParts {
    parts: Vec<ControlPart>,
    stop: Stop,
}

enum Stop {
    End,
    Separator(DirectiveModifiers),
    Terminator(Terminator),
}

#[derive(Clone, Copy)]
struct Boundary {
    terminator: Option<TerminatorKind>,
    allow_separator: bool,
}

impl Parser {
    fn parse_parts(&mut self, boundary: Boundary) -> Result<ParsedParts, ParseError> {
        if self.depth > MAX_NESTING {
            return Err(Self::error(self.index, None, ParseErrorKind::NestingLimit));
        }
        self.depth += 1;
        let result = self.parse_parts_inner(boundary);
        self.depth -= 1;
        result
    }

    fn parse_parts_inner(&mut self, boundary: Boundary) -> Result<ParsedParts, ParseError> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        while let Some(character) = self.characters.get(self.index).copied() {
            if character != '~' {
                literal.push(character);
                self.index += 1;
                continue;
            }
            Self::push_literal(&mut parts, &mut literal);
            let header = self.parse_header()?;
            // A `~[` selector beyond i64 selects no clause; elsewhere it is unusable.
            if header.saturated && header.character != '[' {
                return Err(Self::error(
                    header.modifiers.position,
                    None,
                    ParseErrorKind::InvalidParameter,
                ));
            }
            if header.character == ';' {
                if boundary.allow_separator {
                    return Ok(ParsedParts {
                        parts,
                        stop: Stop::Separator(header.modifiers),
                    });
                }
                return Err(Self::error(
                    header.modifiers.position,
                    Some(';'),
                    ParseErrorKind::UnexpectedTerminator,
                ));
            }
            if let Some(kind) = TerminatorKind::from_character(header.character) {
                if boundary.terminator == Some(kind) {
                    return Ok(ParsedParts {
                        parts,
                        stop: Stop::Terminator(Terminator {
                            kind,
                            colon: header.modifiers.colon,
                            at_sign: header.modifiers.at_sign,
                            position: header.modifiers.position,
                        }),
                    });
                }
                return Err(Self::error(
                    header.modifiers.position,
                    Some(header.character),
                    ParseErrorKind::UnexpectedTerminator,
                ));
            }
            let skip_whitespace = header.character == '\n' && !header.modifiers.colon;
            let directive = self.parse_directive(header)?;
            parts.push(ControlPart::Directive(directive));
            if skip_whitespace {
                while self
                    .characters
                    .get(self.index)
                    .is_some_and(|character| character.is_whitespace() && *character != '\n')
                {
                    self.index += 1;
                }
            }
        }
        Self::push_literal(&mut parts, &mut literal);
        Ok(ParsedParts {
            parts,
            stop: Stop::End,
        })
    }

    /// The parameter, and whether it was too large and became `i64::MAX`.
    fn parse_integer_parameter(
        &mut self,
        directive_position: usize,
    ) -> Result<(Parameter, bool), ParseError> {
        let sign = if self.characters.get(self.index) == Some(&'-') {
            -1_i128
        } else {
            1_i128
        };
        if matches!(self.characters.get(self.index), Some('+' | '-')) {
            self.index += 1;
        }
        let start = self.index;
        let mut value = 0_i128;
        while let Some(character) = self.characters.get(self.index).copied() {
            if !character.is_ascii_digit() {
                break;
            }
            let digit = u32::from(character) - u32::from('0');
            value = value
                .checked_mul(10)
                .and_then(|current| current.checked_add(i128::from(digit)))
                .ok_or_else(|| {
                    Self::error(directive_position, None, ParseErrorKind::InvalidParameter)
                })?;
            self.index += 1;
        }
        if self.index == start {
            return Err(Self::error(
                directive_position,
                None,
                ParseErrorKind::InvalidParameter,
            ));
        }
        let signed = if sign < 0 { -value } else { value };
        let saturated = signed > i128::from(i64::MAX);
        let value = i64::try_from(signed.max(i128::from(i64::MIN))).unwrap_or(i64::MAX);
        Ok((Parameter::Integer(value), saturated))
    }

    fn parse_directive(&mut self, header: Header) -> Result<Directive, ParseError> {
        let kind = DirectiveKind::from_character(header.character).ok_or_else(|| {
            Self::error(
                header.modifiers.position,
                Some(header.character),
                ParseErrorKind::UnknownDirective,
            )
        })?;
        let position = header.modifiers.position;
        let mut function_name = None;
        let (kind, body, terminator) = match kind {
            DirectiveKind::Slash => {
                function_name = Some(self.parse_function_name(position)?);
                (kind, DirectiveBody::None, None)
            }
            DirectiveKind::Conditional => {
                let (segments, terminator) =
                    self.parse_clauses(position, TerminatorKind::RightBracket)?;
                (kind, DirectiveBody::Clauses(segments), Some(terminator))
            }
            DirectiveKind::Iteration | DirectiveKind::CaseConversion => {
                let close = if kind == DirectiveKind::Iteration {
                    TerminatorKind::RightBrace
                } else {
                    TerminatorKind::RightParen
                };
                let parsed = self.parse_parts(Boundary {
                    terminator: Some(close),
                    allow_separator: false,
                })?;
                let Stop::Terminator(terminator) = parsed.stop else {
                    return Err(Self::error(
                        position,
                        None,
                        ParseErrorKind::UnterminatedConstruct {
                            expected: close.character(),
                        },
                    ));
                };
                (
                    kind,
                    DirectiveBody::Sequence(Box::new(FormatControl {
                        parts: parsed.parts,
                    })),
                    Some(terminator),
                )
            }
            DirectiveKind::LogicalBlock | DirectiveKind::Justification => {
                let (segments, terminator) =
                    self.parse_clauses(position, TerminatorKind::GreaterThan)?;
                let kind = if terminator.colon {
                    DirectiveKind::LogicalBlock
                } else {
                    DirectiveKind::Justification
                };
                (kind, DirectiveBody::Clauses(segments), Some(terminator))
            }
            DirectiveKind::A
            | DirectiveKind::S
            | DirectiveKind::W
            | DirectiveKind::C
            | DirectiveKind::R
            | DirectiveKind::D
            | DirectiveKind::B
            | DirectiveKind::O
            | DirectiveKind::X
            | DirectiveKind::F
            | DirectiveKind::E
            | DirectiveKind::G
            | DirectiveKind::Dollar
            | DirectiveKind::Percent
            | DirectiveKind::Ampersand
            | DirectiveKind::Bar
            | DirectiveKind::Tilde
            | DirectiveKind::Newline
            | DirectiveKind::Underscore
            | DirectiveKind::Indent
            | DirectiveKind::Tab
            | DirectiveKind::Star
            | DirectiveKind::Recursive
            | DirectiveKind::Plural
            | DirectiveKind::UpArrow => (kind, DirectiveBody::None, None),
        };
        Ok(Directive {
            position,
            parameters: header.modifiers.parameters,
            colon: header.modifiers.colon,
            at_sign: header.modifiers.at_sign,
            kind,
            function_name,
            body,
            terminator,
            layout_conflict: false,
        })
    }

    fn parse_clauses(
        &mut self,
        opening_position: usize,
        terminator_kind: TerminatorKind,
    ) -> Result<(Vec<ControlSegment>, Terminator), ParseError> {
        let mut segments = Vec::new();
        let mut separator = None;
        loop {
            let parsed = self.parse_parts(Boundary {
                terminator: Some(terminator_kind),
                allow_separator: true,
            })?;
            segments.push(ControlSegment {
                separator,
                control: FormatControl {
                    parts: parsed.parts,
                },
            });
            match parsed.stop {
                Stop::Separator(next) => separator = Some(next),
                Stop::Terminator(terminator) => return Ok((segments, terminator)),
                Stop::End => {
                    return Err(Self::error(
                        opening_position,
                        None,
                        ParseErrorKind::UnterminatedConstruct {
                            expected: terminator_kind.character(),
                        },
                    ));
                }
            }
        }
    }

    fn parse_function_name(&mut self, directive_position: usize) -> Result<String, ParseError> {
        let mut name = String::new();
        while let Some(character) = self.characters.get(self.index).copied() {
            self.index += 1;
            if character == '/' {
                return Ok(name.to_uppercase());
            }
            name.push(character);
        }
        Err(Self::error(
            directive_position,
            Some('/'),
            ParseErrorKind::UnterminatedFunctionName,
        ))
    }

    fn push_literal(parts: &mut Vec<ControlPart>, literal: &mut String) {
        if !literal.is_empty() {
            parts.push(ControlPart::Literal(std::mem::take(literal)));
        }
    }

    const fn error(offset: usize, directive: Option<char>, kind: ParseErrorKind) -> ParseError {
        ParseError {
            offset,
            directive,
            kind,
        }
    }
}
