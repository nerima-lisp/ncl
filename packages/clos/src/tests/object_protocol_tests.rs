use super::*;
use crate::register;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    Ok((runtime, ctx))
}

fn symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let symbol = scope.intern(runtime, package, name)?;
    Ok(scope.get(symbol).as_word())
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, words: &[Word]) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let words = scope.root_many(
        &words
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let list = scope.make_list(runtime, &words)?;
    Ok(scope.get(list).as_word())
}

type Builtin = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;

fn run(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    builtin: Builtin,
    words: &[Word],
) -> Result<(Word, Vec<Word>), ObjectError> {
    let mut values = MultipleValues::new();
    let primary = builtin(ctx, runtime, &BuiltinArgs::new(words), &mut values)?;
    Ok((primary, values.as_slice().to_vec()))
}

fn accepted_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    words: &[Word],
) -> Result<Option<Word>, ObjectError> {
    let mut scope = Scope::new(ctx);
    let arguments = scope.root_many(
        &words
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let [value] = keyword_arguments(&mut scope, runtime, arguments.as_slice(), ["SIZE"])?;
    Ok(value.map(|value| scope.get(value).as_word()))
}

#[test]
fn keyword_arguments_follow_the_lambda_list_rules() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let size = symbol(&mut ctx, &runtime, "KEYWORD", "SIZE")?;
    let other = symbol(&mut ctx, &runtime, "KEYWORD", "OTHER")?;
    let allow = symbol(&mut ctx, &runtime, "KEYWORD", "ALLOW-OTHER-KEYS")?;
    let plain = symbol(&mut ctx, &runtime, "NCL", "SIZE")?;
    let [one, two] = [Word::fixnum(1), Word::fixnum(2)];
    let accepted: [(&[Word], Option<Word>); 5] = [
        (&[], None),
        (&[size, one, size, two], Some(one)),
        (&[allow, Word::NIL, size, one], Some(one)),
        (&[other, one, allow, Word::TRUE, size, two], Some(two)),
        (&[plain, one, allow, Word::TRUE], None),
    ];
    for (words, value) in accepted {
        assert_eq!(accepted_value(&mut ctx, &runtime, words), Ok(value));
    }
    let refused: [&[Word]; 6] = [
        &[size],
        &[other, one],
        &[plain, one],
        &[one, two],
        &[one, two, allow, Word::TRUE],
        &[other, one, allow, Word::NIL, allow, Word::TRUE],
    ];
    for words in refused {
        assert!(accepted_value(&mut ctx, &runtime, words).is_err());
    }
    Ok(())
}

/// Expands `(DEFSTRUCT name slot...)`, which makes the class of the structure.
fn define_structure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    slots: &[Word],
) -> Result<Word, ObjectError> {
    let mut words = vec![symbol(ctx, runtime, COMMON_LISP, "DEFSTRUCT")?, name];
    words.extend_from_slice(slots);
    let form = list(ctx, runtime, &words)?;
    Ok(run(ctx, runtime, defstruct_macro_builtin, &[form])?.0)
}

#[test]
fn a_structure_class_is_named_when_its_definition_is_evaluated() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = symbol(&mut ctx, &runtime, "NCL", "PUBLISHED")?;
    let expansion = define_structure(&mut ctx, &runtime, name, &[])?;
    assert_eq!(lookup_class_designator(&mut ctx, &runtime, name), Ok(None));
    let publication = *form_elements(&ctx, expansion)?
        .get(1)
        .ok_or(ObjectError::Layout)?;
    let publication = form_elements(&ctx, publication)?;
    let operator = symbol(
        &mut ctx,
        &runtime,
        COMMON_LISP,
        "%CLOS-NAME-STRUCTURE-CLASS",
    )?;
    let [actual, _, layout] = publication.as_slice() else {
        return Err(ObjectError::Layout);
    };
    assert_eq!(*actual, operator);
    run(
        &mut ctx,
        &runtime,
        name_structure_class_builtin,
        &[name, *layout],
    )?;
    let class = runtime.structure_class(&mut ctx, layout_argument(*layout)?);
    assert!(class.is_some());
    assert_eq!(lookup_class_designator(&mut ctx, &runtime, name), Ok(class));
    for words in [
        vec![],
        vec![name],
        vec![name, Word::NIL],
        vec![name, Word::fixnum(4_000)],
        vec![Word::fixnum(1), *layout],
    ] {
        assert!(run(&mut ctx, &runtime, name_structure_class_builtin, &words).is_err());
    }
    Ok(())
}

#[test]
fn a_structure_class_allocates_and_saves_its_slots() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = symbol(&mut ctx, &runtime, "NCL", "SAVED")?;
    let first = symbol(&mut ctx, &runtime, "NCL", "FIRST-SLOT")?;
    let second = symbol(&mut ctx, &runtime, "NCL", "SECOND-SLOT")?;
    define_structure(&mut ctx, &runtime, name, &[first, second])?;
    let layout = runtime
        .structure_layout_for_symbol(&ctx, name)
        .ok_or(ObjectError::Layout)?;
    let class = runtime
        .structure_class(&mut ctx, layout)
        .ok_or(ObjectError::Layout)?;
    let (object, _) = run(&mut ctx, &runtime, allocate_instance_builtin, &[class])?;
    assert_eq!(ncl_object::structure_layout(&ctx, object), Ok(layout));
    assert_eq!(ncl_object::structure_ref(&ctx, object, 1), Ok(Word::NIL));

    let key = symbol(&mut ctx, &runtime, "KEYWORD", "SLOT-NAMES")?;
    let environment = symbol(&mut ctx, &runtime, "KEYWORD", "ENVIRONMENT")?;
    let names = list(&mut ctx, &runtime, &[second])?;
    let forms = |ctx: &mut ThreadContext, options: &[Word]| {
        let mut words = vec![object];
        words.extend_from_slice(options);
        run(ctx, &runtime, make_load_form_saving_slots_builtin, &words)
    };
    let assignments = |ctx: &ThreadContext, values: &[Word]| -> Result<usize, ObjectError> {
        let form = *values.last().ok_or(ObjectError::Layout)?;
        Ok(form_elements(ctx, form)?.len())
    };
    let (_, all) = forms(&mut ctx, &[environment, Word::NIL])?;
    // PROGN and one assignment for each slot.
    assert_eq!(assignments(&ctx, &all)?, 3);
    let (_, one) = forms(&mut ctx, &[key, names])?;
    assert_eq!(assignments(&ctx, &one)?, 2);
    assert!(forms(&mut ctx, &[key]).is_err());
    assert_eq!(
        ctx.take_pending_lisp_error(),
        Some(ncl_object::LispError::ProgramError(
            ncl_object::ProgramError::OddKeywordArguments
        ))
    );
    assert!(forms(&mut ctx, &[key, second]).is_err());
    Ok(())
}

#[test]
fn a_class_without_a_layout_allocates_no_structure() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let structure = runtime
        .class(&mut ctx, "STRUCTURE-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let name = symbol(&mut ctx, &runtime, "NCL", "NO-LAYOUT")?;
    let class = make_class(
        &mut ctx,
        &runtime,
        name,
        structure,
        Word::NIL,
        Word::fixnum(1),
    )?;
    for class in [class, structure] {
        assert!(run(&mut ctx, &runtime, allocate_instance_builtin, &[class]).is_err());
    }
    Ok(())
}

#[test]
fn argument_precedence_names_each_required_parameter_once() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let x = symbol(&mut ctx, &runtime, "NCL", "X")?;
    let y = symbol(&mut ctx, &runtime, "NCL", "Y")?;
    let rest = symbol(&mut ctx, &runtime, COMMON_LISP, "&REST")?;
    let z = symbol(&mut ctx, &runtime, "NCL", "Z")?;
    let lambda_list = list(&mut ctx, &runtime, &[x, y, rest, z])?;
    let orders: [(&[Word], Option<Vec<usize>>); 5] = [
        (&[y, x], Some(vec![1, 0])),
        (&[x, y], Some(vec![0, 1])),
        (&[x], None),
        (&[x, x], None),
        (&[x, z], None),
    ];
    for (order, positions) in orders {
        assert_eq!(
            precedence_positions(&ctx, lambda_list, order),
            Ok(positions)
        );
    }
    assert_eq!(specificity_in_order(vec![4, 9], &[1, 0]), Ok(vec![9, 4]));
    assert_eq!(specificity_in_order(vec![4, 9], &[]), Ok(vec![4, 9]));
    assert!(specificity_in_order(vec![4], &[1]).is_err());
    Ok(())
}

#[test]
fn applied_argument_precedence_needs_a_known_lambda_list() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let [name, x, y] = intern_names(
        &mut scope,
        &runtime,
        [("NCL", "ORDERED"), ("NCL", "X"), ("NCL", "Y")],
    )?;
    let order = make_form(&mut scope, &runtime, &[y, x])?;
    assert!(apply_argument_precedence(&mut scope, &runtime, name, order).is_err());
    assert_eq!(argument_precedence(&mut scope, &runtime, name), Ok(vec![]));
    let lambda_list = make_form(&mut scope, &runtime, &[x, y])?;
    set_generic_lambda_list(&mut scope, &runtime, name, lambda_list)?;
    apply_argument_precedence(&mut scope, &runtime, name, order)?;
    assert_eq!(
        argument_precedence(&mut scope, &runtime, name),
        Ok(vec![1, 0])
    );
    let short = make_form(&mut scope, &runtime, &[x])?;
    for malformed in [short, x] {
        assert!(apply_argument_precedence(&mut scope, &runtime, name, malformed).is_err());
    }
    assert_eq!(
        argument_precedence(&mut scope, &runtime, name),
        Ok(vec![1, 0])
    );
    Ok(())
}

#[test]
fn argument_precedence_orders_the_applicable_methods() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let [name, x, top, integer] = intern_names(
        &mut scope,
        &runtime,
        [
            ("NCL", "RANKED"),
            ("NCL", "X"),
            (COMMON_LISP, "T"),
            (COMMON_LISP, "INTEGER"),
        ],
    )?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let mut entries = scope.root_many(&[]);
    for (classes, method) in [([integer, top], 1), ([top, integer], 2)] {
        let mut specializers = scope.root_many(&[]);
        for class in classes {
            let specializer = make_form(&mut scope, &runtime, &[x, class])?;
            dispatch_push_handle(&mut scope, &mut specializers, specializer);
        }
        let specializers = scope.make_list(&runtime, &specializers)?;
        let method = scope.root(Local::from_word(Word::fixnum(method)));
        let entry = make_form(
            &mut scope,
            &runtime,
            &[specializers, nil, nil, method, nil, nil, nil],
        )?;
        dispatch_push_handle(&mut scope, &mut entries, entry);
    }
    let registry = scope.make_list(&runtime, &entries)?;
    set_method_registry(&mut scope, &runtime, name, registry)?;
    let arguments = scope.root_many(&[Word::fixnum(7), Word::fixnum(8)].map(Local::from_word));
    for (positions, expected) in [([0, 1], [1, 2]), ([1, 0], [2, 1])] {
        set_argument_precedence(&mut scope, &runtime, name, &positions)?;
        let methods = applicable_method_words(&mut scope, &runtime, name, &arguments)?;
        let methods = methods
            .iter()
            .map(|method| scope.get(*method).as_word())
            .collect::<Vec<_>>();
        assert_eq!(methods, expected.map(Word::fixnum));
    }
    Ok(())
}

#[test]
fn a_method_keeps_the_class_of_a_removed_name() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = symbol(&mut ctx, &runtime, "NCL", "REMOVED")?;
    let parameter = symbol(&mut ctx, &runtime, "NCL", "PARAMETER")?;
    let class = make_class(&mut ctx, &runtime, name, Word::NIL, Word::NIL, Word::NIL)?;
    runtime.define_class(&mut ctx, "REMOVED".to_owned(), class)?;
    let entry = list(&mut ctx, &runtime, &[parameter, name])?;
    let specializers = list(&mut ctx, &runtime, &[entry])?;
    let mut scope = Scope::new(&mut ctx);
    let specializers = scope.root(Local::from_word(specializers));
    let resolved = specializers_with_classes(&mut scope, &runtime, specializers)?;
    let resolved = scope.get(resolved).as_word();
    let instance = make_instance(scope.context_mut(), &runtime, class, &[])?;
    let removed = Word::UNBOUND; // check-added-lines: allow(unbound) class registry placeholder
    runtime.define_class(scope.context_mut(), "REMOVED".to_owned(), removed)?;
    let matched = |scope: &mut Scope<'_>, object| {
        dispatch_method_match(scope.context_mut(), &runtime, resolved, &[object])
    };
    assert!(matches!(matched(&mut scope, instance), Ok(Some(_))));
    assert!(matches!(matched(&mut scope, Word::fixnum(1)), Ok(None)));
    Ok(())
}

#[test]
fn a_method_combination_is_known_once_its_definition_expands() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let [name, key, short_key] = intern_names(
        &mut scope,
        &runtime,
        [
            ("NCL", "NOTED"),
            ("NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME),
            ("NCL", SHORT_METHOD_COMBINATION_KEY_NAME),
        ],
    )?;
    let operator = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let form = make_form(&mut scope, &runtime, &[operator, name])?;
    let again = make_form(&mut scope, &runtime, &[operator, name])?;
    for definition in [form, again] {
        let words = [scope.get(definition).as_word()];
        run(
            scope.context_mut(),
            &runtime,
            define_method_combination_macro_builtin,
            &words,
        )?;
        let known = symbol_plist_property(&mut scope, name, key)?.ok_or(ObjectError::Layout)?;
        assert_eq!(scope.get(known).as_word(), scope.get(form).as_word());
        assert!(symbol_plist_property(&mut scope, name, short_key)?.is_some());
    }
    Ok(())
}
