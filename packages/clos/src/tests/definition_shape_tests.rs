//! Which DEFCLASS and DEFGENERIC forms expand, which are a `program-error`,
//! and which are not a form at all.

use super::definition_failure_tests::{EXPANDED, Expander, REJECTED, expand};
use super::defstruct_option_shape_tests::{Datum, L, S, build};
use super::*;
use Datum::{Dotted, Keyword as K, Standard as C, Text};

const ONE: Datum<'static> = Datum::Word(Word::fixnum(1));
const NIL: Datum<'static> = Datum::Word(Word::NIL);

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

/// The operator of the expansion of `form`.
fn operator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    expander: Expander,
    form: Datum<'_>,
) -> Result<String, ObjectError> {
    let mut scope = Scope::new(ctx);
    let form = build(&mut scope, runtime, form)?;
    expand(&mut scope, runtime, expander, form)
}

fn defclass(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    tail: &[Datum<'_>],
) -> Result<String, ObjectError> {
    let mut form = vec![C("DEFCLASS")];
    form.extend_from_slice(tail);
    operator(ctx, runtime, defclass_macro_builtin, L(&form))
}

/// CLHS DEFCLASS, "Exceptional Situations".
#[test]
fn a_malformed_slot_is_a_program_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let slots: [&[Datum<'_>]; 6] = [
        &[ONE],
        &[S("A"), K("INITARG")],
        &[S("A"), ONE, ONE],
        &[S("A"), K("INITFORM"), ONE, K("INITFORM"), ONE],
        &[S("A"), K("ALLOCATION"), ONE, K("ALLOCATION"), K("CLASS")],
        &[S("A"), K("UNKNOWN"), ONE],
    ];
    for (index, slot) in slots.into_iter().enumerate() {
        let tail = [S("BOX"), NIL, L(&[L(slot)])];
        let result = defclass(&mut ctx, &runtime, &tail)?;
        assert_eq!(result, REJECTED, "slot {index}");
    }
    Ok(())
}

#[test]
fn a_malformed_class_option_is_a_program_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let documentation = L(&[K("DOCUMENTATION"), Text("a box")]);
    let options: [&[Datum<'_>]; 7] = [
        &[K("DOCUMENTATION")],
        &[NIL],
        &[L(&[ONE])],
        &[L(&[K("UNKNOWN"), ONE])],
        &[documentation, documentation],
        &[L(&[K("DEFAULT-INITARGS"), K("A")])],
        &[L(&[K("DEFAULT-INITARGS"), K("A"), ONE, K("A"), ONE])],
    ];
    for (index, option) in options.into_iter().enumerate() {
        let mut tail = vec![S("BOX"), NIL, NIL];
        tail.extend_from_slice(option);
        let result = defclass(&mut ctx, &runtime, &tail)?;
        assert_eq!(result, REJECTED, "option {index}");
    }
    Ok(())
}

#[test]
fn a_class_form_that_is_not_a_list_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let improper = Dotted(&[S("A"), ONE]);
    for (index, form) in [
        Dotted(&[C("DEFCLASS"), S("BOX"), ONE]),
        L(&[C("DEFCLASS")]),
        L(&[C("DEFCLASS"), S("BOX"), improper]),
        L(&[C("DEFCLASS"), S("BOX"), NIL, improper]),
        L(&[C("DEFCLASS"), S("BOX"), NIL, L(&[improper])]),
        L(&[C("DEFCLASS"), S("BOX"), NIL, NIL, improper]),
    ]
    .into_iter()
    .enumerate()
    {
        let result = operator(&mut ctx, &runtime, defclass_macro_builtin, form);
        assert_eq!(result, Err(ObjectError::TypeError), "form {index}");
    }
    let missing = defclass_macro_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[]),
        &mut MultipleValues::new(),
    );
    assert_eq!(missing, Err(ObjectError::TypeError));
    Ok(())
}

/// The descriptors of the slots that the class `name` itself defines.
fn direct_slots(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Vec<Word>, ObjectError> {
    let class = runtime.class(ctx, name).ok_or(ObjectError::TypeError)?;
    let slots = simple_vector_ref(ctx, class, CLASS_SLOTS)?;
    (0..simple_vector_length(ctx, slots)?)
        .map(|index| simple_vector_ref(ctx, slots, index))
        .collect()
}

#[test]
fn a_slot_keeps_the_initargs_it_is_given() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let slots = [
        L(&[S("A"), K("INITARG"), K("ONLY")]),
        L(&[S("B"), K("INITARG"), NIL]),
        L(&[S("C"), K("ALLOCATION"), ONE]),
    ];
    let tail = [S("BOX"), NIL, L(&slots)];
    assert_eq!(defclass(&mut ctx, &runtime, &tail)?, EXPANDED);
    let slots = direct_slots(&mut ctx, &runtime, "BOX")?;
    let initargs = slots
        .iter()
        .map(|slot| simple_vector_ref(&ctx, *slot, 1))
        .collect::<Result<Vec<_>, _>>()?;
    let mut scope = Scope::new(&mut ctx);
    let only = scope.intern(&runtime, "KEYWORD", "ONLY")?;
    let only = scope.get(only).as_word();
    // CLHS 7.1.1: the name of an initialization argument can be NIL.
    let named_nil = initargs.get(1).copied().ok_or(ObjectError::TypeError)?;
    assert_eq!(form_elements(scope.context(), named_nil)?, [Word::NIL]);
    assert_eq!(initargs, [only, named_nil, Word::NIL]);
    // Only a class-allocated slot has a cell for its value.
    for slot in slots {
        assert_eq!(simple_vector_length(scope.context(), slot)?, 3);
    }
    Ok(())
}

#[test]
fn a_class_with_one_superclass_inherits_from_it() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for tail in [
        [S("PARENT"), NIL],
        [S("CHILD"), L(&[S("PARENT")])],
        [S("CHILD"), L(&[S("PARENT")])],
    ] {
        assert_eq!(defclass(&mut ctx, &runtime, &tail)?, EXPANDED);
    }
    let parent = runtime
        .class(&mut ctx, "PARENT")
        .ok_or(ObjectError::TypeError)?;
    let child = runtime
        .class(&mut ctx, "CHILD")
        .ok_or(ObjectError::TypeError)?;
    let superclass = simple_vector_ref(&ctx, child, CLASS_DIRECT_SUPERCLASS)?;
    assert_eq!(superclass, parent);
    Ok(())
}

#[test]
fn evaluating_a_class_definition_again_keeps_the_class() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut define = |slot: Datum<'_>| {
        let mut scope = Scope::new(&mut ctx);
        let mut words = Vec::new();
        for datum in [S("BOX"), NIL, L(&[slot])] {
            words.push(build(&mut scope, &runtime, datum)?);
        }
        let words = words
            .into_iter()
            .map(|handle| scope.get(handle).as_word())
            .collect::<Vec<_>>();
        define_class_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&words),
            &mut MultipleValues::new(),
        )?;
        runtime
            .class(scope.context_mut(), "BOX")
            .ok_or(ObjectError::TypeError)
    };
    let class = define(S("A"))?;
    assert_eq!(define(L(&[S("A"), K("INITARG"), K("A")])), Ok(class));
    assert_eq!(define(L(&[ONE])), Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn default_initargs_are_stored_in_the_class() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let class = make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let mut set = |words: &[Word]| {
        set_default_initargs_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(words),
            &mut MultipleValues::new(),
        )
    };
    assert!(set(&[]).is_err());
    assert!(set(&[class]).is_err());
    assert!(set(&[Word::fixnum(1), Word::TRUE]).is_err());
    assert_eq!(set(&[class, Word::TRUE]), Ok(Word::NIL));
    let stored = simple_vector_ref(&ctx, class, CLASS_DEFAULT_INITARGS)?;
    assert_eq!(stored, Word::TRUE);
    Ok(())
}

/// CLHS DEFGENERIC: `:argument-precedence-order` names each required parameter
/// once, and an unknown option is a `program-error`.
#[test]
fn a_generic_accepts_only_its_own_options() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let order = K("ARGUMENT-PRECEDENCE-ORDER");
    for (index, (option, expected)) in [
        (L(&[order, S("B"), S("A")]), EXPANDED),
        (L(&[order, S("A")]), REJECTED),
        (L(&[order, S("A"), S("KEY")]), REJECTED),
        (L(&[K("UNKNOWN"), ONE]), REJECTED),
        (L(&[K("METHOD-COMBINATION"), S("UNDEFINED")]), REJECTED),
        (L(&[K("METHOD-COMBINATION"), ONE]), REJECTED),
        (L(&[K("METHOD-COMBINATION")]), REJECTED),
        (K("METHOD"), REJECTED),
    ]
    .into_iter()
    .enumerate()
    {
        let lambda_list = L(&[S("A"), S("B"), C("&KEY"), S("KEY")]);
        let form = L(&[C("DEFGENERIC"), S("AREA"), lambda_list, option]);
        let result = operator(&mut ctx, &runtime, defgeneric_macro_builtin, form)?;
        assert_eq!(result, expected, "option {index}");
    }
    Ok(())
}
