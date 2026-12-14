use super::*;

#[test]
fn slot_value_setf_definition_names_the_registered_writer() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let reader = scope.intern(&runtime, COMMON_LISP, "SLOT-VALUE")?;
    let writer = scope.intern(&runtime, COMMON_LISP, "SLOT-VALUE-SET")?;
    let key = scope.intern(&runtime, "NCL", "DEFINITION")?;
    let definition =
        symbol_plist_property(&mut scope, reader, key)?.ok_or(ObjectError::TypeError)?;
    let definition_word = scope.get(definition).as_word();
    let values = scope.list_to_handle_vec(Local::<Word>::from_word(definition_word))?;
    assert_eq!(values.as_slice().len(), 1);
    assert_eq!(scope.get(values.as_slice()[0]), scope.get(writer));
    Ok(())
}

#[test]
fn defstruct_conc_name_accepts_string_symbol_and_omitted_value() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let name = scope.intern(&runtime, "NCL", "CONC-TEST")?;
    let key = scope.intern(&runtime, "KEYWORD", "CONC-NAME")?;
    let slot = scope.intern(&runtime, "NCL", "FIELD")?;
    let prefix = scope.make_string(&runtime, &['W', 'A', '-'])?;
    let symbol_prefix = scope.intern(&runtime, "NCL", "PREFIX-")?;
    for value in [
        Some(scope.get(prefix).as_word()),
        Some(scope.get(symbol_prefix).as_word()),
        Some(Word::NIL),
        None,
        Some(Word::fixnum(3)),
    ] {
        let mut option_words = vec![scope.get(key).as_word()];
        option_words.extend(value);
        let option = list(&mut scope, &runtime, &option_words)?;
        let header_words = [scope.get(name).as_word(), scope.get(option).as_word()];
        let header = list(&mut scope, &runtime, &header_words)?;
        let form_words = [
            scope.get(defstruct).as_word(),
            scope.get(header).as_word(),
            scope.get(slot).as_word(),
        ];
        let form = list(&mut scope, &runtime, &form_words)?;
        let arguments = [scope.get(form).as_word()];
        let result = defstruct_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        );
        assert_eq!(result.is_ok(), value != Some(Word::fixnum(3)));
    }
    Ok(())
}

#[test]
fn creation_and_reinitialization_keep_builtin_base_methods() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    for name in ["MAKE-INSTANCE", "REINITIALIZE-INSTANCE"] {
        let mut scope = Scope::new(&mut ctx);
        let symbol = scope.intern(&runtime, COMMON_LISP, name)?;
        let quoted_name = quoted(&mut scope, &runtime, symbol)?;
        assert!(initialization_base(&mut scope, &runtime, symbol, quoted_name)?.is_some());
        let original = symbol_function(scope.context(), scope.get(symbol).as_word())?;
        let arguments = [scope.get(symbol).as_word()];
        drop(scope);
        clos_ensure_initialization_base_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        )?;
        let mut scope = Scope::new(&mut ctx);
        let symbol = scope.intern(&runtime, COMMON_LISP, name)?;
        let registry = method_registry(&mut scope, &runtime, symbol)?;
        let registry = dispatch_list_to_handles(&mut scope, registry)?;
        assert_eq!(registry.len(), 1);
        let entry = dispatch_list_to_handles(&mut scope, registry.as_slice()[0])?;
        assert_eq!(scope.get(entry.as_slice()[2]).as_word(), original);
    }
    Ok(())
}

#[test]
fn short_method_combination_validates_options() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(&runtime, "NCL", "TIMES")?;
    let operator_key = scope.intern(&runtime, "KEYWORD", "OPERATOR")?;
    let identity_key = scope.intern(&runtime, "KEYWORD", "IDENTITY-WITH-ONE-ARGUMENT")?;
    let documentation_key = scope.intern(&runtime, "KEYWORD", "DOCUMENTATION")?;
    let unknown_key = scope.intern(&runtime, "KEYWORD", "UNKNOWN")?;
    let operator = scope.intern(&runtime, COMMON_LISP, "*")?;
    let documentation = scope.make_string(&runtime, &['x'])?;
    let define = scope.get(define).as_word();
    let name = scope.get(name).as_word();
    let operator_key = scope.get(operator_key).as_word();
    let identity_key = scope.get(identity_key).as_word();
    let documentation_key = scope.get(documentation_key).as_word();
    let unknown_key = scope.get(unknown_key).as_word();
    let operator = scope.get(operator).as_word();
    let documentation = scope.get(documentation).as_word();
    for (options, valid) in [
        (vec![], true),
        (vec![operator_key, operator, identity_key, Word::TRUE], true),
        (vec![documentation_key, documentation], true),
        (vec![documentation_key, Word::fixnum(1)], false),
        (vec![operator_key, Word::fixnum(1)], false),
        (vec![unknown_key, Word::NIL], false),
        (vec![operator_key], false),
    ] {
        let mut words = vec![define, name];
        words.extend(options);
        let form = list(&mut scope, &runtime, &words)?;
        let arguments = [scope.get(form).as_word()];
        let result = define_method_combination_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        );
        assert_eq!(result.is_ok(), valid);
    }
    Ok(())
}

fn list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    words: &[Word],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let roots = scope.root_many(
        &words
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    scope.make_list(runtime, &roots)
}

#[test]
fn defclass_accepts_bare_and_list_slot_specifiers() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defclass = scope.intern(&runtime, COMMON_LISP, "DEFCLASS")?;
    let name = scope.intern(&runtime, "NCL", "BARE-SLOTS-TEST")?;
    let first = scope.intern(&runtime, "NCL", "FIRST-SLOT")?;
    let second = scope.intern(&runtime, "NCL", "SECOND-SLOT")?;
    let second_word = scope.get(second).as_word();
    let second_list = list(&mut scope, &runtime, &[second_word])?;
    let slot_words = [scope.get(first).as_word(), scope.get(second_list).as_word()];
    let slots = list(&mut scope, &runtime, &slot_words)?;
    let form_words = [
        scope.get(defclass).as_word(),
        scope.get(name).as_word(),
        Word::NIL,
        scope.get(slots).as_word(),
    ];
    let form = list(&mut scope, &runtime, &form_words)?;
    let form_word = scope.get(form).as_word();
    drop(scope);
    let input = [form_word];
    let result = defclass_macro_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    assert_eq!(result, Word::NIL);
    let class = runtime
        .class(&mut ctx, "BARE-SLOTS-TEST")
        .ok_or(ObjectError::Layout)?;
    let slots = simple_vector_ref(&ctx, class, CLASS_SLOTS)?;
    assert_eq!(simple_vector_length(&ctx, slots)?, 2);
    Ok(())
}

#[test]
fn defgeneric_accepts_declare_option() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defgeneric = scope.intern(&runtime, COMMON_LISP, "DEFGENERIC")?;
    let name = scope.intern(&runtime, "NCL", "DECLARED-GENERIC-TEST")?;
    let arg = scope.intern(&runtime, "NCL", "ARG")?;
    let declare = scope.intern(&runtime, COMMON_LISP, "DECLARE")?;
    let optimize = scope.intern(&runtime, COMMON_LISP, "OPTIMIZE")?;
    let safety = scope.intern(&runtime, COMMON_LISP, "SAFETY")?;
    let quality_words = [scope.get(safety).as_word(), Word::fixnum(3)];
    let quality = list(&mut scope, &runtime, &quality_words)?;
    let optimization_words = [scope.get(optimize).as_word(), scope.get(quality).as_word()];
    let optimization = list(&mut scope, &runtime, &optimization_words)?;
    let declaration_words = [
        scope.get(declare).as_word(),
        scope.get(optimization).as_word(),
    ];
    let declaration = list(&mut scope, &runtime, &declaration_words)?;
    let arg_word = scope.get(arg).as_word();
    let args = list(&mut scope, &runtime, &[arg_word])?;
    let form_words = [
        scope.get(defgeneric).as_word(),
        scope.get(name).as_word(),
        scope.get(args).as_word(),
        scope.get(declaration).as_word(),
    ];
    let form = list(&mut scope, &runtime, &form_words)?;
    let form_word = scope.get(form).as_word();
    drop(scope);
    let input = [form_word];
    let result = defgeneric_macro_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    assert_eq!(symbol_name_string(&ctx, car(&ctx, result)?)?, "PROGN");
    Ok(())
}
