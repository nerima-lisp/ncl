use ncl_printer::{LayoutText, StringSink};

use crate::executor::{FormatOutput, execute_control};
use crate::model::{Directive, DirectiveBody, TerminatorKind};

use super::{FlowResult, Output, State, invalid_use};

pub(super) fn execute(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
) -> FlowResult {
    let parameters = state.parameters(directive)?;
    let Some(terminator) = directive.terminator else {
        return Err(invalid_use(directive));
    };
    let DirectiveBody::Sequence(body) = &directive.body else {
        return Err(invalid_use(directive));
    };
    if !parameters.is_empty()
        || terminator.kind != TerminatorKind::RightParen
        || terminator.colon
        || terminator.at_sign
    {
        return Err(invalid_use(directive));
    }
    let mut sink = StringSink::new();
    let mut nested = FormatOutput::new(&mut sink, output.room());
    nested.column = output.column;
    nested.line_start = output.line_start;
    nested.recording = output.recording.as_ref().map(|_| LayoutText::new());
    nested.fill = output.fill;
    let result = execute_control(state, body, &mut nested);
    let (column, line_start) = (nested.column, nested.line_start);
    let recorded = nested.recording.take();
    let mut case = CaseConversion {
        uppercase: match (directive.colon, directive.at_sign) {
            (false, false) => Uppercase::Nothing,
            (true, false) => Uppercase::EachWordStart,
            (false, true) => Uppercase::FirstWordStart,
            (true, true) => Uppercase::Everything,
        },
        in_word: false,
        found_word: false,
    };
    if let Some((recording, recorded)) = output.recording.as_mut().zip(recorded) {
        let converted = recorded.map_characters(|character| case.convert(character));
        output.written = output.written.saturating_add(converted.characters().len());
        recording.append(converted);
        output.column = column;
        output.line_start = line_start;
    } else {
        let converted = sink
            .into_string()
            .chars()
            .map(|character| case.convert(character))
            .collect::<String>();
        output.write_str(&converted)?;
    }
    result
}

/// The characters `~(` converts to uppercase; the others become lowercase.
#[derive(Clone, Copy)]
enum Uppercase {
    Nothing,
    EachWordStart,
    FirstWordStart,
    Everything,
}

/// The conversion `~(` applies, one character at a time.
struct CaseConversion {
    uppercase: Uppercase,
    in_word: bool,
    found_word: bool,
}

impl CaseConversion {
    fn convert(&mut self, character: char) -> String {
        let alphanumeric = character.is_alphanumeric();
        let starts_word = alphanumeric && !self.in_word;
        let first_word_start = starts_word && !self.found_word;
        self.in_word = alphanumeric;
        self.found_word |= alphanumeric;
        let upper = match self.uppercase {
            Uppercase::Nothing => false,
            Uppercase::EachWordStart => starts_word,
            Uppercase::FirstWordStart => first_word_start,
            Uppercase::Everything => true,
        };
        if upper {
            character.to_uppercase().collect()
        } else {
            character.to_lowercase().collect()
        }
    }
}
