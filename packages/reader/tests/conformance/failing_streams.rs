//! `READ` from a stream whose functions fail, or damage the readtable, at a chosen call.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, RustBuiltin, ThreadContext, Word, car, cdr, make_cons, put,
    readtable_offset, rplaca,
};

use crate::support::Lisp;

const TEXT: &str = "1/2 3";

const PARAMETERS: &[Parameter] = &[
    parameter("FIRST"),
    parameter("SECOND"),
    parameter("THIRD"),
    parameter("FOURTH"),
];

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

/// The character `stream` is at. A stream is a list of the calls left before the
/// fault, the position in `TEXT`, and the readtable the fault damages; without a
/// readtable, the call itself fails.
fn character_at(ctx: &mut ThreadContext, stream: Word, advance: i64) -> Result<Word, ObjectError> {
    let calls_left = car(ctx, stream)?.as_fixnum().ok_or(ObjectError::Layout)?;
    rplaca(ctx, stream, Word::fixnum(calls_left - 1))?;
    let rest = cdr(ctx, stream)?;
    if calls_left == 0 {
        let table = cdr(ctx, rest).and_then(|rest| car(ctx, rest))?;
        if table == Word::NIL {
            return Err(ObjectError::ControlError);
        }
        put(ctx, table, readtable_offset::SYNTAX, Word::NIL)?;
    }
    let position = car(ctx, rest)?.as_fixnum().ok_or(ObjectError::Layout)?;
    rplaca(ctx, rest, Word::fixnum(position + advance))?;
    ctx.collect(true)?;
    let index = usize::try_from(position).map_err(|_| ObjectError::Layout)?;
    let character = TEXT.chars().nth(index);
    Ok(character.map_or(Word::NIL, |ch| Word::character(u32::from(ch))))
}

fn read_char(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    character_at(ctx, args.get(0).ok_or(ObjectError::Layout)?, 1)
}

fn peek_char(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    character_at(ctx, args.get(1).ok_or(ObjectError::Layout)?, 0)
}

fn lisp_with_failing_streams() -> Lisp {
    let mut lisp = Lisp::without_streams();
    lisp.ctx.set_gc_stress(false);
    let functions: [(&str, RustBuiltin); 2] = [("READ-CHAR", read_char), ("PEEK-CHAR", peek_char)];
    for (name, function) in functions {
        lisp.runtime
            .register_builtin(
                &mut lisp.ctx,
                BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
                BuiltinImplementation::adapted(
                    Builtin {
                        lambda_list: LambdaList::with_optional(&[], PARAMETERS),
                        convention: BuiltinConvention::Adapted,
                    },
                    function,
                    |args| Ok(args.as_slice().to_vec()),
                )
                .with_nested_evaluation(),
            )
            .unwrap();
    }
    lisp.ctx.set_gc_stress(true);
    lisp
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    CallFails,
    ReadtableDamaged,
}

fn list(lisp: &mut Lisp, items: &[&HeapRootedWord]) -> HeapRootedWord {
    let list = lisp.root(Word::NIL);
    for item in items.iter().rev() {
        let cons = make_cons(&mut lisp.ctx, &lisp.runtime, item.get(), list.get()).unwrap();
        list.set(cons);
    }
    list
}

/// Place the fault at each source call of `name` in turn, until it comes too late
/// to stop the read. Returns the errors, and the position after the read.
fn fault_at_each_call(name: &str, fault: Fault) -> (Vec<ObjectError>, Option<i64>) {
    let mut lisp = lisp_with_failing_streams();
    let nil = lisp.root(Word::NIL);
    let start = lisp.root(Word::fixnum(0));
    let mut errors = Vec::new();
    for calls in 0..32 {
        let table = lisp.call("COMMON-LISP", "COPY-READTABLE", &[&nil]).unwrap();
        lisp.set("*READTABLE*", &table);
        let calls = lisp.root(Word::fixnum(calls));
        let damaged = if fault == Fault::ReadtableDamaged {
            &table
        } else {
            &nil
        };
        let stream = list(&mut lisp, &[&calls, &start, damaged]);
        match lisp.call("COMMON-LISP", name, &[&stream]) {
            Ok(form) => {
                assert_eq!(lisp.show(form.get()), "1/2");
                let position = cdr(&lisp.ctx, stream.get()).unwrap();
                return (errors, car(&lisp.ctx, position).unwrap().as_fixnum());
            }
            Err(error) => errors.push(error),
        }
        assert_eq!(lisp.ctx.take_pending_lisp_error(), None);
    }
    panic!("{name} never finished: {errors:?}");
}

#[test]
fn a_failure_after_the_token_reaches_the_caller_of_read() {
    let (token, position) = fault_at_each_call("READ-PRESERVING-WHITESPACE", Fault::CallFails);
    assert_eq!(position, Some(3));
    let (all, position) = fault_at_each_call("READ", Fault::CallFails);
    assert_eq!(position, Some(4));
    // READ goes on to peek at the whitespace and then to read it.
    assert_eq!(all, vec![ObjectError::ControlError; token.len() + 2]);
    assert_eq!(token, vec![ObjectError::ControlError; token.len()]);
}

#[test]
fn a_readtable_damaged_after_the_token_fails_the_read() {
    let (token, position) =
        fault_at_each_call("READ-PRESERVING-WHITESPACE", Fault::ReadtableDamaged);
    assert_eq!(position, Some(3));
    let (all, position) = fault_at_each_call("READ", Fault::ReadtableDamaged);
    assert_eq!(position, Some(4));
    // Only the peek at the whitespace is followed by a look at its syntax.
    assert_eq!(all, vec![ObjectError::TypeError; token.len() + 1]);
    assert_eq!(token, vec![ObjectError::TypeError; token.len()]);
}
