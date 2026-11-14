use super::*;

#[test]
fn defgeneric_long_form_combination_preserves_option_arguments_and_lambda_list()
-> Result<(), ObjectError> {
    // CLHS 7.6.6.3: custom DEFGENERIC arguments belong to the combination's option lambda list.
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let combination = scope.intern(&runtime, "NCL", "WEIGHTED-CUSTOM")?;
    let definition_key = scope.intern(&runtime, "NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME)?;
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let scale = scope.intern(&runtime, "NCL", "SCALE")?;
    let scale_word = scope.get(scale).as_word();
    let combination_lambda_list = make_list(&mut scope, &runtime, &[scale_word])?;
    let empty_groups = scope.root_many(&[]);
    let groups = scope.make_list(&runtime, &empty_groups)?;
    let define_word = scope.get(define).as_word();
    let combination_word = scope.get(combination).as_word();
    let combination_lambda_list_word = scope.get(combination_lambda_list).as_word();
    let groups_word = scope.get(groups).as_word();
    let definition = make_list(
        &mut scope,
        &runtime,
        &[
            define_word,
            combination_word,
            combination_lambda_list_word,
            groups_word,
        ],
    )?;
    set_symbol_plist_property(
        &mut scope,
        &runtime,
        combination,
        definition_key,
        definition,
    )?;
    let combination_word = scope.get(combination).as_word();
    let option_form = scope.intern(&runtime, "NCL", "OPTION-FORM")?;
    let option_form_word = scope.get(option_form).as_word();
    let method_combination = scope.intern(&runtime, "KEYWORD", "METHOD-COMBINATION")?;
    let method_combination_word = scope.get(method_combination).as_word();
    let option_fields = [
        method_combination_word,
        combination_word,
        option_form_word,
        Word::fixnum(23),
    ];
    let option = make_list(&mut scope, &runtime, &option_fields)?;
    let option_word = scope.get(option).as_word();
    let value = scope.intern(&runtime, "NCL", "VALUE")?;
    let value_word = scope.get(value).as_word();
    let lambda_list = make_list(&mut scope, &runtime, &[value_word])?;
    let lambda_list_word = scope.get(lambda_list).as_word();
    let form = defgeneric_form(
        &mut scope,
        &runtime,
        "CUSTOM-COMBINATION-GENERIC",
        Some(lambda_list_word),
        &[option_word],
    )?;
    let mut form_word = scope.get(form).as_word();
    let _form_root = ncl_object::push_heap_root(&runtime, &mut form_word);
    drop(scope);

    let input = [form_word];
    let args = BuiltinArgs::new(&input);
    let mut values = MultipleValues::new();
    let mut expansion_word = defgeneric_macro_builtin(&mut context, &runtime, &args, &mut values)?;
    let _expansion_root = ncl_object::push_heap_root(&runtime, &mut expansion_word);
    let mut scope = Scope::new(&mut context);
    let forms = list_words(&mut scope, expansion_word)?;
    assert_eq!(symbol_name_string(scope.context(), forms[0])?, "PROGN");
    let set_combination = list_words(&mut scope, forms[2])?;
    let quoted_descriptor = list_words(&mut scope, set_combination[2])?;
    let descriptor = list_words(&mut scope, quoted_descriptor[1])?;
    assert_eq!(descriptor[0], combination_word);
    assert_eq!(
        symbol_name_string(scope.context(), descriptor[1])?,
        "MOST-SPECIFIC-FIRST"
    );
    let descriptor_options = list_words(&mut scope, descriptor[2])?;
    assert_eq!(descriptor_options, [option_form_word, Word::fixnum(23)]);
    let generic_lambda_list = list_words(&mut scope, set_combination[4])?;
    assert_eq!(
        symbol_name_string(scope.context(), generic_lambda_list[0])?,
        "QUOTE"
    );
    assert_eq!(
        list_words(&mut scope, generic_lambda_list[1])?,
        [value_word]
    );
    Ok(())
}
