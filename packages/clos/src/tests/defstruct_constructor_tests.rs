use super::*;

#[test]
fn defstruct_constructor_nil_omits_constructor_and_rejects_bad_header_options()
-> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let defun = scope.intern(&runtime, COMMON_LISP, "DEFUN")?;
    let name = scope.intern(&runtime, "NCL", "NO-CONSTRUCTOR")?;
    let constructor = scope.intern(&runtime, "KEYWORD", "CONSTRUCTOR")?;
    let default_constructor = scope.intern(&runtime, "NCL", "MAKE-NO-CONSTRUCTOR")?;
    let constructor_word = scope.get(constructor).as_word();
    let name_word = scope.get(name).as_word();
    let defstruct_word = scope.get(defstruct).as_word();
    let option = list(&mut scope, &runtime, &[constructor_word, Word::NIL])?;
    let option_word = scope.get(option).as_word();
    let header = list(&mut scope, &runtime, &[name_word, option_word])?;
    let header_word = scope.get(header).as_word();
    let form = list(&mut scope, &runtime, &[defstruct_word, header_word])?;
    let input = [scope.get(form).as_word()];
    let expansion = defstruct_macro_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    let definitions = form_elements(scope.context(), expansion)?;
    let mut names = Vec::new();
    for form in definitions.iter().skip(1) {
        let fields = form_elements(scope.context(), *form)?;
        if fields.first() == Some(&scope.get(defun).as_word()) {
            names.push(*fields.get(1).ok_or(ObjectError::Layout)?);
        }
    }
    assert_eq!(names.len(), 2);
    assert!(!names.contains(&scope.get(default_constructor).as_word()));
    let unknown = scope.intern(&runtime, "KEYWORD", "UNKNOWN-OPTION")?;
    for fields in [
        vec![scope.get(unknown).as_word()],
        vec![scope.get(unknown).as_word(), Word::TRUE],
    ] {
        let option = list(&mut scope, &runtime, &fields)?;
        let option_word = scope.get(option).as_word();
        let header = list(&mut scope, &runtime, &[name_word, option_word])?;
        let header_word = scope.get(header).as_word();
        let form = list(&mut scope, &runtime, &[defstruct_word, header_word])?;
        let input = [scope.get(form).as_word()];
        assert!(matches!(
            defstruct_macro_builtin(
                scope.context_mut(),
                &runtime,
                &BuiltinArgs::new(&input),
                &mut MultipleValues::new()
            ),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}
