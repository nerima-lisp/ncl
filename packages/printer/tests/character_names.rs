#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! Characters print as `#\` and a name, or as themselves.

use ncl_object::{Runtime, ThreadContext, Word, char_name};
use ncl_printer::{CharSink, PrintError, PrintOptions, StringSink, write};

/// A sink that refuses every character once `remaining` have been accepted.
struct FullSink {
    remaining: usize,
}

impl CharSink for FullSink {
    fn write_char(&mut self, _character: char) -> Result<(), PrintError> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| PrintError::Sink("full".to_owned()))?;
        Ok(())
    }
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

fn print(character: char, options: &PrintOptions) -> String {
    let (runtime, mut ctx) = context();
    let mut sink = StringSink::new();
    let word = Word::character(u32::from(character));
    write(&mut ctx, &runtime, word, &mut sink, options).unwrap();
    sink.into_string()
}

#[test]
fn control_characters_print_by_name() {
    for character in ('\0'..='\u{ff}').filter(|character| character.is_control()) {
        assert_eq!(
            print(character, &PrintOptions::new()),
            format!("#\\{}", char_name(character).unwrap()),
        );
        assert_eq!(
            print(character, &PrintOptions::new().with_escape(false)),
            character.to_string()
        );
    }
}

#[test]
fn graphic_characters_print_as_themselves() {
    for character in ['!', '0', 'A', '_', 'a', '~', 'é', 'あ'] {
        assert_eq!(
            print(character, &PrintOptions::new()),
            format!("#\\{character}")
        );
    }
}

#[test]
fn a_full_sink_stops_the_name_at_every_character() {
    let (runtime, mut ctx) = context();
    for (character, length) in [('\u{1}', "#\\Soh".len()), ('a', "#\\a".len())] {
        let word = Word::character(u32::from(character));
        for remaining in 0..=length {
            let mut sink = FullSink { remaining };
            let expected = if remaining == length {
                Ok(())
            } else {
                Err(PrintError::Sink("full".to_owned()))
            };
            assert_eq!(
                write(&mut ctx, &runtime, word, &mut sink, &PrintOptions::new()),
                expected,
                "{character:?} after {remaining}"
            );
        }
    }
}
