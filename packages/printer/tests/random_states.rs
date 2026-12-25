#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! How random states print, and how a failure to print one reaches the caller.

use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_instance, make_simple_vector,
    make_string, with_root, with_rooted_slice,
};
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

/// Fills the heap with strings that `roots` keep alive.
fn fill_heap(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    roots: &mut [Word],
) -> Result<(), ObjectError> {
    let mut free = roots.iter_mut();
    for characters in [65_535, 4_095, 255, 15, 0] {
        let text = vec!['x'; characters];
        while let Ok(string) = make_string(ctx, runtime, &text) {
            *free.next().ok_or(ObjectError::Layout)? = string;
        }
    }
    Ok(())
}

#[test]
fn a_readable_print_reports_that_the_heap_is_full() {
    let mut config = Runtime::new().unwrap().gc_config();
    config.dynamic_space_size = 1024 * 1024;
    let runtime = Runtime::with_config(config).unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let plain = PrintOptions::new();
    let readable = plain.with_readably(true);
    let class = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    runtime.register_library_word("RANDOM-STATE", class);
    let state = make_instance(&mut ctx, &runtime, class, &[Word::fixnum(42)]).unwrap();
    let state = HeapRootedWord::new(&ctx, state.into()).unwrap();

    with_rooted_slice(&mut ctx, &[Word::NIL; 1_024], |ctx, roots| {
        fill_heap(ctx, &runtime, roots)?;
        let mut sink = StringSink::new();
        assert_eq!(write(ctx, &runtime, state.get(), &mut sink, &plain), Ok(()));
        // The readable form depends on `*READ-EVAL*`, which is not interned yet.
        let mut sink = StringSink::new();
        let printed = write(ctx, &runtime, state.get(), &mut sink, &readable);
        assert!(
            matches!(printed, Err(PrintError::Object(ObjectError::Storage(_)))),
            "{printed:?}"
        );
        assert_eq!(sink.into_string(), "");

        roots.fill(Word::NIL);
        ctx.collect(true)?;
        let mut sink = StringSink::new();
        assert_eq!(
            write(ctx, &runtime, state.get(), &mut sink, &readable),
            Ok(())
        );
        Ok(())
    })
    .unwrap();
}
