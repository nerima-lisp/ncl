//! `copy_readtable_to` given words that are not well-formed readtables.

#![expect(clippy::unwrap_used, reason = "Tests assert on reader behavior.")]

use ncl_object::{Runtime, ThreadContext, Word, make_simple_vector};
use ncl_reader::{
    CustomMacroKind, Readtable, copy_readtable_to, set_macro_character, standard_readtable,
};
use ncl_readtables::{Readtable as ObjectReadtable, make_readtable};

fn context(runtime: &Runtime) -> ThreadContext {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime).unwrap();
    ctx
}

fn not_a_readtable() -> Readtable {
    Readtable::from(ObjectReadtable::from_word(Word::fixnum(1)))
}

#[test]
fn copying_rejects_a_source_or_destination_that_is_not_a_readtable() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let table = standard_readtable(&mut ctx, &runtime).unwrap();
    assert!(copy_readtable_to(&mut ctx, &runtime, not_a_readtable(), None).is_err());
    let destination = Some(not_a_readtable());
    assert!(copy_readtable_to(&mut ctx, &runtime, table, destination).is_err());
}

#[test]
fn copying_rejects_malformed_tables() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let number = Word::fixnum(1);
    let entries = [Word::NIL; 256];
    let vector = make_simple_vector(&mut ctx, &runtime, &entries).unwrap();
    for (syntax, dispatch) in [(number, vector), (vector, number)] {
        let table = make_readtable(&mut ctx, &runtime, syntax, dispatch, number).unwrap();
        let table = Readtable::from(table);
        assert!(copy_readtable_to(&mut ctx, &runtime, table, None).is_err());
    }
}

#[test]
fn copying_keeps_a_user_macro_function() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let table = standard_readtable(&mut ctx, &runtime).unwrap();
    let function = Word::fixnum(7);
    let kind = CustomMacroKind::Terminating;
    set_macro_character(&mut ctx, &runtime, table, '!', Some(function), kind).unwrap();
    let copy = copy_readtable_to(&mut ctx, &runtime, table, None).unwrap();
    assert_eq!(
        ncl_reader::get_macro_character(&mut ctx, copy, '!'),
        Ok(Some(function))
    );
}
