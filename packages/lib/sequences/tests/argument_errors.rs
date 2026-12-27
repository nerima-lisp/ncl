//! Tests for the type errors, element comparison, and in-place updates of the
//! sequence and list builtins.

use std::cell::Cell;

use ncl_arrays::ArrayOptions;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, LispError, ObjectError, ObjectType, Runtime,
    ThreadContext, Word,
};

thread_local! {
    static SIGNALLED: Cell<Option<LispError>> = const { Cell::new(None) };
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the registration signature is fallible even when this callback cannot fail"
)]
fn record_error(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    SIGNALLED.set(Some(error));
    Ok(Word::NIL)
}

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    runtime.register_lisp_error_converter(record_error);
    Ok((runtime, ctx))
}

fn builtin(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(builtin(ctx, runtime, name)?)?;
    runtime.call_builtin_from_generated_code(ctx, function, args)
}

fn signalled(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Option<LispError> {
    assert_eq!(
        call(ctx, runtime, name, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    assert_eq!(ctx.take_pending_condition(), Some(Word::NIL), "{name}");
    SIGNALLED.take()
}

fn symbol(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(ncl_object::Package::from_word(package)
        .intern(ctx, runtime, name)?
        .0)
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, items: &[Word]) -> Result<Word, ObjectError> {
    call(ctx, runtime, "LIST", items)
}

#[test]
fn sequence_builtins_name_the_argument_that_is_not_a_sequence() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let atom = builtin(&mut ctx, &runtime, "ATOM")?;
    let atom = HeapRootedWord::new(&ctx, atom)?;
    let list_type = symbol(&mut ctx, &runtime, "LIST")?;
    let list_type = HeapRootedWord::new(&ctx, list_type)?;
    let bad = Word::fixnum(5);
    let zero = Word::fixnum(0);
    let nil = Word::NIL;
    let (atom, list_type) = (atom.get(), list_type.get());
    let cases: &[(&str, &[Word])] = &[
        ("LENGTH", &[bad]),
        ("COPY-SEQ", &[bad]),
        ("REVERSE", &[bad]),
        ("NREVERSE", &[bad]),
        ("ELT", &[bad, zero]),
        ("SUBSEQ", &[bad, zero]),
        ("FILL", &[bad, zero]),
        ("REPLACE", &[bad, nil]),
        ("REPLACE", &[nil, bad]),
        ("CONCATENATE", &[list_type, bad]),
        ("FIND", &[zero, bad]),
        ("POSITION", &[zero, bad]),
        ("COUNT", &[zero, bad]),
        ("FIND-IF", &[atom, bad]),
        ("POSITION-IF-NOT", &[atom, bad]),
        ("COUNT-IF", &[atom, bad]),
        ("REMOVE", &[zero, bad]),
        ("DELETE-IF", &[atom, bad]),
        ("SUBSTITUTE", &[zero, zero, bad]),
        ("NSUBSTITUTE-IF", &[zero, atom, bad]),
        ("REMOVE-DUPLICATES", &[bad]),
        ("DELETE-DUPLICATES", &[bad]),
        ("SEARCH", &[bad, nil]),
        ("SEARCH", &[nil, bad]),
        ("MISMATCH", &[bad, nil]),
        ("MISMATCH", &[nil, bad]),
        ("MAP", &[nil, atom, bad]),
        ("MAP-INTO", &[bad, atom]),
        ("MAP-INTO", &[nil, atom, bad]),
        ("EVERY", &[atom, bad]),
        ("REDUCE", &[atom, bad]),
        ("SORT", &[bad, atom]),
        ("STABLE-SORT", &[bad, atom]),
        ("MERGE", &[list_type, bad, nil, atom]),
        ("MERGE", &[list_type, nil, bad, atom]),
    ];
    for (name, arguments) in cases {
        assert_eq!(
            signalled(&mut ctx, &runtime, name, arguments),
            Some(LispError::TypeError {
                datum: bad,
                expected: ObjectType::Sequence
            }),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn mapping_builtins_name_the_argument_that_is_not_a_function() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bad = Word::fixnum(5);
    let items = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let items = HeapRootedWord::new(&ctx, items)?;
    let (items, nil) = (items.get(), Word::NIL);
    let cases: &[(&str, &[Word])] = &[
        ("EVERY", &[bad, items]),
        ("SOME", &[bad, items]),
        ("NOTANY", &[bad, items]),
        ("NOTEVERY", &[bad, items]),
        ("EVERY", &[bad, nil]),
        ("MAP", &[nil, bad, items]),
        ("MAP-INTO", &[items, bad, items]),
        ("MAPCAR", &[bad, items]),
        ("MAPC", &[bad, items]),
        ("MAPCAN", &[bad, items]),
        ("MAPLIST", &[bad, items]),
        ("MAPL", &[bad, items]),
        ("MAPCON", &[bad, items]),
        ("REDUCE", &[bad, items]),
    ];
    for (name, arguments) in cases {
        assert_eq!(
            signalled(&mut ctx, &runtime, name, arguments),
            Some(LispError::TypeError {
                datum: bad,
                expected: ObjectType::Function
            }),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn list_builtins_name_the_argument_that_is_not_a_list() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let atom = builtin(&mut ctx, &runtime, "ATOM")?;
    let atom = HeapRootedWord::new(&ctx, atom)?;
    let vector = ncl_object::make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let vector = HeapRootedWord::new(&ctx, vector)?;
    let zero = Word::fixnum(0);
    let nil = Word::NIL;
    for use_vector in [false, true] {
        let bad = if use_vector {
            vector.get()
        } else {
            Word::fixnum(5)
        };
        let atom = atom.get();
        let cases: &[(&str, &[Word])] = &[
            ("RPLACA", &[bad, zero]),
            ("RPLACD", &[bad, zero]),
            ("MAPCAR", &[atom, bad]),
            ("MAPC", &[atom, bad]),
            ("MAPCAN", &[atom, bad]),
            ("MAPLIST", &[atom, nil, bad]),
            ("MAPL", &[atom, bad]),
            ("MAPCON", &[atom, bad]),
            ("UNION", &[bad, nil]),
            ("UNION", &[nil, bad]),
            ("INTERSECTION", &[bad, nil]),
            ("SET-DIFFERENCE", &[nil, bad]),
            ("SET-EXCLUSIVE-OR", &[bad, nil]),
            ("SUBSETP", &[bad, nil]),
            ("SUBSETP", &[nil, bad]),
            ("ADJOIN", &[zero, bad]),
            ("NUNION", &[bad, nil]),
            ("NINTERSECTION", &[nil, bad]),
            ("NSET-DIFFERENCE", &[bad, nil]),
            ("NSET-EXCLUSIVE-OR", &[nil, bad]),
            ("MEMBER", &[zero, bad]),
            ("MEMBER-IF", &[atom, bad]),
            ("ASSOC", &[zero, bad]),
            ("ASSOC-IF", &[atom, bad]),
            ("RASSOC", &[zero, bad]),
            ("RASSOC-IF-NOT", &[atom, bad]),
            ("PAIRLIS", &[bad, nil]),
            ("PAIRLIS", &[nil, bad]),
            ("PAIRLIS", &[nil, nil, bad]),
            ("GET-PROPERTIES", &[bad, nil]),
        ];
        for (name, arguments) in cases {
            assert_eq!(
                signalled(&mut ctx, &runtime, name, arguments),
                Some(LispError::TypeError {
                    datum: bad,
                    expected: ObjectType::Cons
                }),
                "{name}"
            );
        }
    }
    Ok(())
}

#[test]
fn association_builtins_name_the_malformed_entry() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let atom = builtin(&mut ctx, &runtime, "ATOM")?;
    let atom = HeapRootedWord::new(&ctx, atom)?;
    let bad = Word::fixnum(5);
    let items = list(&mut ctx, &runtime, &[bad])?;
    let items = HeapRootedWord::new(&ctx, items)?;
    for (name, key) in [
        ("ASSOC", bad),
        ("RASSOC", bad),
        ("ASSOC-IF", atom.get()),
        ("RASSOC-IF", atom.get()),
    ] {
        assert_eq!(
            signalled(&mut ctx, &runtime, name, &[key, items.get()]),
            Some(LispError::TypeError {
                datum: bad,
                expected: ObjectType::Cons
            }),
            "{name}"
        );
    }
    for arguments in [[items.get(), Word::NIL], [Word::NIL, items.get()]] {
        assert_eq!(
            signalled(&mut ctx, &runtime, "PAIRLIS", &arguments),
            Some(LispError::TypeError {
                datum: Word::NIL,
                expected: ObjectType::Cons
            })
        );
    }
    Ok(())
}

#[test]
fn negative_counts_are_not_unsigned_bytes() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let negative = Word::fixnum(-1);
    let nil = Word::NIL;
    let cases: &[(&str, &[Word], Word)] = &[
        ("MAKE-LIST", &[negative], negative),
        ("MAKE-LIST", &[nil], nil),
        ("LAST", &[nil, negative], negative),
        ("BUTLAST", &[nil, negative], negative),
        ("NBUTLAST", &[nil, negative], negative),
        ("NTH", &[negative, nil], negative),
        ("NTHCDR", &[negative, nil], negative),
    ];
    for (name, arguments, datum) in cases {
        let error = signalled(&mut ctx, &runtime, name, arguments);
        let expected_type = symbol(&mut ctx, &runtime, "UNSIGNED-BYTE")?;
        assert_eq!(
            error,
            Some(LispError::Condition(ConditionErrorData::TypeError {
                datum: *datum,
                expected_type
            })),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn elements_are_compared_with_eql_by_default() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let element = HeapRootedWord::new(&ctx, element.into())?;
    let items = list(&mut ctx, &runtime, &[Word::fixnum(1), element.get()])?;
    let items = HeapRootedWord::new(&ctx, items)?;
    let probe = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let probe = HeapRootedWord::new(&ctx, probe.into())?;
    let pattern = list(&mut ctx, &runtime, &[probe.get()])?;
    let pattern = HeapRootedWord::new(&ctx, pattern)?;
    assert_ne!(probe.get(), element.get());
    for (name, first, expected) in [
        ("COUNT", &probe, 1),
        ("POSITION", &probe, 1),
        ("SEARCH", &pattern, 1),
    ] {
        assert_eq!(
            call(&mut ctx, &runtime, name, &[first.get(), items.get()])?,
            Word::fixnum(expected),
            "{name}"
        );
    }
    let rest = call(&mut ctx, &runtime, "REMOVE", &[probe.get(), items.get()])?;
    assert_eq!(
        call(&mut ctx, &runtime, "LENGTH", &[rest])?,
        Word::fixnum(1)
    );
    Ok(())
}

#[test]
fn nreverse_updates_vectors_in_place() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let array = ncl_arrays::make_array(
        &mut ctx,
        &runtime,
        &[4],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(9),
            adjustable: true,
            fill_pointer: Some(3),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    let array = HeapRootedWord::new(&ctx, array)?;
    for index in 0..3_u8 {
        let value = Word::fixnum(i64::from(index));
        ncl_arrays::array_row_major_set(&mut ctx, array.get(), usize::from(index), value)?;
    }
    let reversed = call(&mut ctx, &runtime, "NREVERSE", &[array.get()])?;
    assert_eq!(reversed, array.get());
    assert_eq!(ncl_arrays::fill_pointer(&ctx, array.get()), Ok(3));
    assert_eq!(
        (0..4)
            .map(|index| ncl_arrays::array_row_major_ref(&ctx, array.get(), index))
            .collect::<Result<Vec<_>, _>>()?,
        [2, 1, 0, 9].map(Word::fixnum)
    );

    let text = ncl_object::make_string(&mut ctx, &runtime, &['a', 'b'])?;
    let text = HeapRootedWord::new(&ctx, text)?;
    let reversed = call(&mut ctx, &runtime, "NREVERSE", &[text.get()])?;
    assert_eq!(reversed, text.get());
    assert_eq!(ncl_object::string_ref(&ctx, text.get(), 0), Ok('b'));
    Ok(())
}

#[test]
fn list_arguments_reject_characters() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bad = Word::character(u32::from(' '));
    let zero = Word::fixnum(0);
    let cases: &[(&str, &[Word])] = &[
        ("CAR", &[bad]),
        ("CDR", &[bad]),
        ("LDIFF", &[bad, zero]),
        ("NTH", &[zero, bad]),
        ("NTHCDR", &[zero, bad]),
    ];
    for (name, arguments) in cases {
        assert_eq!(
            signalled(&mut ctx, &runtime, name, arguments),
            Some(LispError::TypeError {
                datum: bad,
                expected: ObjectType::Cons
            }),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn nth_accepts_dotted_and_circular_lists() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let dotted = call(&mut ctx, &runtime, "CONS", &[one, two])?;
    let dotted = HeapRootedWord::new(&ctx, dotted)?;
    let first = [Word::fixnum(0), dotted.get()];
    assert_eq!(call(&mut ctx, &runtime, "NTH", &first), Ok(one));
    for (name, index) in [("NTH", 1), ("NTH", 2), ("NTHCDR", 2)] {
        let arguments = [Word::fixnum(index), dotted.get()];
        assert_eq!(
            signalled(&mut ctx, &runtime, name, &arguments),
            Some(LispError::TypeError {
                datum: two,
                expected: ObjectType::Cons
            }),
            "{name} {index}"
        );
    }

    let circular = list(&mut ctx, &runtime, &[one, two])?;
    let circular = HeapRootedWord::new(&ctx, circular)?;
    let last = ncl_object::cdr(&ctx, circular.get())?;
    ncl_object::rplacd(&mut ctx, last, circular.get())?;
    for (index, expected) in [(0, one), (1, two), (2, one), (5, two)] {
        let arguments = [Word::fixnum(index), circular.get()];
        assert_eq!(
            call(&mut ctx, &runtime, "NTH", &arguments),
            Ok(expected),
            "{index}"
        );
    }
    Ok(())
}
