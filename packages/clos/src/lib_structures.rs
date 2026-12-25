fn structure_make_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let layout = args.required(0).and_then(layout_argument)?;
    let slots = (1..args.len())
        .filter_map(|index| args.get(index))
        .collect::<Vec<_>>();
    ncl_object::make_structure(ctx, runtime, layout, &slots)
}

fn fixnum_argument<T: TryFrom<i64>>(word: Word) -> Result<T, ObjectError> {
    Fixnum::try_from_word(word)
        .ok()
        .and_then(|number| T::try_from(number.value()).ok())
        .ok_or(ObjectError::TypeError)
}

fn layout_argument(word: Word) -> Result<ncl_object::StructureLayout, ObjectError> {
    fixnum_argument::<u32>(word).map(ncl_object::StructureLayout::from)
}

/// Signal a `TYPE-ERROR` unless `object` is a structure of the class that
/// `layout` designates, or of a class that includes it.
fn check_structure_layout(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    layout: Word,
) -> Result<(), ObjectError> {
    let expected = layout_argument(layout)?;
    if let Ok(actual) = ncl_object::structure_layout(ctx, object)
        && (actual == expected || runtime.structure_layout_is_a(actual, expected))
    {
        return Ok(());
    }
    let expected_type = runtime.structure_class(ctx, expected).ok_or(ObjectError::Layout)?;
    ctx.set_pending_lisp_error(ncl_object::LispError::Condition(
        ncl_object::typed::ConditionErrorData::TypeError {
            datum: object,
            expected_type,
        },
    ));
    Err(ObjectError::TypeError)
}

/// The first argument, or a `TYPE-ERROR` naming it unless it is a structure.
fn require_structure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    match ncl_object::structure_layout(ctx, object) {
        Ok(_) => Ok(object),
        Err(_) => Err(ncl_conditions::type_error(ctx, runtime, object, "STRUCTURE-OBJECT")),
    }
}

fn structure_ref_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let index = args.required(1).and_then(fixnum_argument::<usize>)?;
    let object = args.required(0)?;
    check_structure_layout(ctx, runtime, object, args.required(2)?)?;
    ncl_object::structure_ref(ctx, object, index)
}

fn structure_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let index = args.required(1).and_then(fixnum_argument::<usize>)?;
    let object = args.required(0)?;
    check_structure_layout(ctx, runtime, object, args.required(3)?)?;
    let value = args.required(2)?;
    ncl_object::structure_set(ctx, object, index, value)?;
    Ok(value)
}

fn structure_predicate_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    let expected = args.required(1).and_then(layout_argument)?;
    Ok(if let Ok(layout) = ncl_object::structure_layout(ctx, object)
        && runtime.structure_layout_is_a(layout, expected)
    {
        Word::TRUE
    } else {
        Word::NIL
    })
}

fn structure_copy_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = require_structure(ctx, runtime, args)?;
    copy_structure(ctx, runtime, object)
}

fn copy_structure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: Word,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let object: ncl_object::Handle<'_, Word> =
        scope.root(ncl_object::Local::from_word(source));
    let object_word = scope.get(object).as_word();
    let layout = ncl_object::structure_layout(scope.context(), object_word)?;
    let count = runtime.structure_layout_size(layout).ok_or(ObjectError::Layout)?;
    let mut slots: ncl_object::HandleVec<'_, Word> = scope.root_many(&[]);
    for index in 0..count {
        let value = ncl_object::structure_ref(scope.context(), object_word, index)?;
        slots.push(&mut scope, ncl_object::Local::from_word(value));
    }
    let slot_words = slots
        .iter()
        .map(|slot| scope.get(*slot).as_word())
        .collect::<Vec<_>>();
    ncl_object::make_structure(scope.context_mut(), runtime, layout, &slot_words)
}

#[cfg(test)]
mod structure_tests {
    use super::*;

    #[test]
    fn structure_copy_survives_gc_stress_and_strict_forwarding() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut context = ThreadContext::new();
        context.register(&runtime)?;
        let layout = runtime.register_structure_layout(2)?;
        let source = ncl_object::make_structure(
            &mut context,
            &runtime,
            layout,
            &[Word::fixnum(11), Word::fixnum(22)],
        )?;
        context.set_strict_forwarding(true);
        context.set_gc_stress(true);
        let copy = copy_structure(&mut context, &runtime, source)?;
        assert_eq!(ncl_object::structure_ref(&context, copy, 0), Ok(Word::fixnum(11)));
        assert_eq!(ncl_object::structure_ref(&context, copy, 1), Ok(Word::fixnum(22)));
        Ok(())
    }
}

const fn descriptor(arity: BuiltinArity) -> Builtin {
    match arity {
        BuiltinArity::One => Builtin {
            lambda_list: LambdaList::fixed(ARGS_1),
            convention: ncl_object::BuiltinConvention::Direct(Arity::exact(1)),
        },
        BuiltinArity::Two => Builtin {
            lambda_list: LambdaList::fixed(ARGS_2),
            convention: ncl_object::BuiltinConvention::Direct(Arity::exact(2)),
        },
        BuiltinArity::Three => Builtin {
            lambda_list: LambdaList::fixed(ARGS_3),
            convention: ncl_object::BuiltinConvention::Direct(Arity::exact(3)),
        },
        BuiltinArity::Four => Builtin {
            lambda_list: LambdaList::fixed(ARGS_4),
            convention: ncl_object::BuiltinConvention::Direct(Arity::exact(4)),
        },
    }
}
