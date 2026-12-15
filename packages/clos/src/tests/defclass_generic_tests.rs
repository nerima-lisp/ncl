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

#[test]
fn dispatch_rejects_malformed_eql_and_missing_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let eql_word = scope.get(eql).as_word();
    let malformed = list(&mut scope, &runtime, &[eql_word])?;
    let malformed_word = scope.get(malformed).as_word();
    assert!(matches!(
        dispatch_eql_specializer(scope.context(), malformed_word),
        Err(ObjectError::TypeError)
    ));
    let other = scope.intern(&runtime, "NCL", "OTHER")?;
    let other_word = scope.get(other).as_word();
    let other_form = list(&mut scope, &runtime, &[other_word])?;
    let other_form_word = scope.get(other_form).as_word();
    assert!(dispatch_eql_specializer(scope.context(), other_form_word)?.is_none());
    let variable = scope.intern(&runtime, "NCL", "X")?;
    let variable_word = scope.get(variable).as_word();
    let spec = list(&mut scope, &runtime, &[variable_word, Word::TRUE])?;
    let spec_word = scope.get(spec).as_word();
    let specs = list(&mut scope, &runtime, &[spec_word])?;
    let specializers_word = scope.get(specs).as_word();
    assert!(
        dispatch_method_match(scope.context_mut(), &runtime, specializers_word, &[])?.is_none()
    );
    Ok(())
}

#[test]
fn defstruct_header_predicate_and_copier_options() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let name = scope.intern(&runtime, "NCL", "OPTIONS-TEST")?;
    let predicate = scope.intern(&runtime, "KEYWORD", "PREDICATE")?;
    let copier = scope.intern(&runtime, "KEYWORD", "COPIER")?;
    let custom = scope.intern(&runtime, "NCL", "CUSTOM")?;
    for value in [Word::NIL, scope.get(custom).as_word()] {
        let predicate_words = [scope.get(predicate).as_word(), value];
        let predicate_option = list(&mut scope, &runtime, &predicate_words)?;
        let copier_words = [scope.get(copier).as_word(), value];
        let copier_option = list(&mut scope, &runtime, &copier_words)?;
        let header_words = [
            scope.get(name).as_word(),
            scope.get(predicate_option).as_word(),
            scope.get(copier_option).as_word(),
        ];
        let header = list(&mut scope, &runtime, &header_words)?;
        let form_words = [scope.get(defstruct).as_word(), scope.get(header).as_word()];
        let form = list(&mut scope, &runtime, &form_words)?;
        let arguments = [scope.get(form).as_word()];
        defstruct_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        )?;
    }
    Ok(())
}

#[test]
fn class_definition_helpers_preserve_superclasses_and_kind() {
    let builtin = class("CHILD", Some("PARENT"));
    assert_eq!(builtin.name.as_str(), "CHILD");
    assert_eq!(builtin.superclass.map(BuiltinName::as_str), Some("PARENT"));
    assert!(builtin.secondary_superclass.is_none());
    assert_eq!(builtin.kind.word(), Word::fixnum(0));
    let root = class("ROOT", None);
    assert!(root.superclass.is_none());
    let multiple = class_with_superclasses("CHILD", "LEFT", "RIGHT");
    assert_eq!(multiple.superclass.map(BuiltinName::as_str), Some("LEFT"));
    assert_eq!(
        multiple.secondary_superclass.map(BuiltinName::as_str),
        Some("RIGHT")
    );
    let standard = standard_class("STANDARD", Some("ROOT"));
    assert_eq!(standard.superclass.map(BuiltinName::as_str), Some("ROOT"));
    assert_eq!(standard.kind.word(), Word::NIL);
    assert!(standard_class("ROOT", None).superclass.is_none());
}

#[test]
fn generic_and_combination_reject_malformed_options() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "BAD-OPTIONS")?;
    let invalid = scope.root(Local::from_word(Word::fixnum(1)));
    assert!(defgeneric_method_forms(&mut scope, &runtime, name, &[invalid])?.is_none());

    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let key = scope.intern(&runtime, "KEYWORD", "GENERIC-FUNCTION")?;
    let key_word = scope.get(key).as_word();
    let clause = list(&mut scope, &runtime, &[key_word])?;
    let words = [
        scope.get(define).as_word(),
        scope.get(name).as_word(),
        Word::NIL,
        Word::NIL,
        scope.get(clause).as_word(),
    ];
    let form = list(&mut scope, &runtime, &words)?;
    let arguments = [scope.get(form).as_word()];
    assert!(matches!(
        define_method_combination_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        ),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn defstruct_nested_include_applies_slot_override() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let parent = scope.intern(&runtime, "NCL", "INCLUDE-PARENT")?;
    let child = scope.intern(&runtime, "NCL", "INCLUDE-CHILD")?;
    let slot = scope.intern(&runtime, "NCL", "INCLUDE-SLOT")?;
    let include = scope.intern(&runtime, "KEYWORD", "INCLUDE")?;
    let parent_words = [
        scope.get(defstruct).as_word(),
        scope.get(parent).as_word(),
        scope.get(slot).as_word(),
    ];
    let parent_form = list(&mut scope, &runtime, &parent_words)?;
    let parent_args = [scope.get(parent_form).as_word()];
    defstruct_macro_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&parent_args),
        &mut MultipleValues::new(),
    )?;
    let override_words = [scope.get(slot).as_word(), Word::fixnum(7)];
    let override_form = list(&mut scope, &runtime, &override_words)?;
    let include_words = [
        scope.get(parent).as_word(),
        scope.get(override_form).as_word(),
    ];
    let include_value = list(&mut scope, &runtime, &include_words)?;
    let option_words = [
        scope.get(include).as_word(),
        scope.get(include_value).as_word(),
    ];
    let option = list(&mut scope, &runtime, &option_words)?;
    let header_words = [scope.get(child).as_word(), scope.get(option).as_word()];
    let header = list(&mut scope, &runtime, &header_words)?;
    let form_words = [scope.get(defstruct).as_word(), scope.get(header).as_word()];
    let form = list(&mut scope, &runtime, &form_words)?;
    let arguments = [scope.get(form).as_word()];
    defstruct_macro_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&arguments),
        &mut MultipleValues::new(),
    )?;
    let class = runtime
        .class(scope.context_mut(), "INCLUDE-CHILD")
        .ok_or(ObjectError::Layout)?;
    let slots = ncl_object::simple_vector_ref(scope.context(), class, CLASS_EFFECTIVE_SLOTS)?;
    let descriptor = ncl_object::simple_vector_ref(scope.context(), slots, 0)?;
    assert_eq!(
        ncl_object::simple_vector_ref(scope.context(), descriptor, 1)?,
        Word::fixnum(7)
    );
    Ok(())
}

#[test]
fn generic_rejects_improper_option_list() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "IMPROPER-OPTIONS")?;
    let option_key = scope.intern(&runtime, "KEYWORD", "METHOD")?;
    let tail = scope.root(Local::from_word(Word::fixnum(1)));
    let option = scope.make_cons(&runtime, option_key, tail)?;
    assert!(defgeneric_method_forms(&mut scope, &runtime, name, &[option])?.is_none());
    Ok(())
}

#[path = "coverage_capacity_tests.rs"]
mod coverage_capacity_tests;

#[test]
fn long_method_combination_rejects_invalid_groups_and_clauses() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(&runtime, "NCL", "BAD-GROUPS")?;
    let argument_key = scope.intern(&runtime, "KEYWORD", "ARGUMENTS")?;
    let tail = scope.root(Local::from_word(Word::fixnum(1)));
    let improper_group = scope.make_cons(&runtime, name, tail)?;
    let improper_clause = scope.make_cons(&runtime, argument_key, tail)?;
    let empty_group = list(&mut scope, &runtime, &[Word::NIL])?;
    let group_word = scope.get(improper_group).as_word();
    let bad_groups = list(&mut scope, &runtime, &[group_word])?;
    for (groups, clause) in [
        (Some(empty_group), None),
        (Some(bad_groups), None),
        (None, Some(improper_clause)),
    ] {
        let group_word = groups.map_or(Word::NIL, |value| scope.get(value).as_word());
        let mut words = vec![
            scope.get(define).as_word(),
            scope.get(name).as_word(),
            Word::NIL,
            group_word,
        ];
        if let Some(clause) = clause {
            words.push(scope.get(clause).as_word());
        }
        let form = list(&mut scope, &runtime, &words)?;
        let input = [scope.get(form).as_word()];
        assert!(matches!(
            define_method_combination_macro_builtin(
                scope.context_mut(),
                &runtime,
                &BuiltinArgs::new(&input),
                &mut MultipleValues::new(),
            ),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}
