#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! How random states print, and how a failure to print one reaches the caller.

use ncl_object::{Runtime, ThreadContext, Word, make_instance, make_simple_vector, with_root};
use ncl_printer::{CharSink, PrintError, PrintOptions, StringSink, write};

struct FullSink;

impl CharSink for FullSink {
    fn write_char(&mut self, _character: char) -> Result<(), PrintError> {
        Err(PrintError::Sink("full".to_owned()))
    }
}

/// Prints an instance of the random state class that has `slots`.
fn print_state(slots: &[Word], sink: &mut dyn CharSink) -> Result<(), PrintError> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut class = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    with_root(&mut ctx, &mut class, |ctx, class| {
        runtime.register_library_word("RANDOM-STATE", *class);
        let state = make_instance(ctx, &runtime, *class, slots)?;
        Ok(write(
            ctx,
            &runtime,
            state.into(),
            sink,
            &PrintOptions::new(),
        ))
    })
    .unwrap()
}

#[test]
fn a_random_state_prints_with_its_seed() {
    let mut sink = StringSink::new();
    let printed = print_state(&[Word::fixnum(42)], &mut sink);
    assert_eq!(printed, Ok(()));
    assert_eq!(
        sink.into_string(),
        "#.(NCL-EXT::%RANDOM-STATE-FROM-SEED 42.)"
    );
}

#[test]
fn a_random_state_without_a_fixnum_seed_is_an_error() {
    for slots in [&[][..], &[Word::NIL][..]] {
        let mut sink = StringSink::new();
        let printed = print_state(slots, &mut sink);
        assert!(matches!(printed, Err(PrintError::Object(_))), "{printed:?}");
        assert_eq!(sink.into_string(), "");
    }
}

#[test]
fn a_failed_write_reaches_the_caller() {
    let printed = print_state(&[Word::fixnum(42)], &mut FullSink);
    assert_eq!(printed, Err(PrintError::Sink("full".to_owned())));
}
