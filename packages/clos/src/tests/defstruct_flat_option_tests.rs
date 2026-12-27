use super::*;

#[test]
fn defstruct_flat_options_control_generated_definitions() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let name = scope.intern(&runtime, "NCL", "FLAT-OPTIONS")?;
    let predicate = scope.intern(&runtime, "NCL", ":PREDICATE")?;
    let copier = scope.intern(&runtime, "NCL", ":COPIER")?;
    let defun = scope.intern(&runtime, COMMON_LISP, "DEFUN")?;
    let constructor = scope.intern(&runtime, "NCL", "MAKE-FLAT-OPTIONS")?;
    let pred_name = scope.intern(&runtime, "NCL", "FLAT-OPTIONS-P")?;
    let copy_name = scope.intern(&runtime, "NCL", "COPY-FLAT-OPTIONS")?;
    let words = [
        scope.get(defstruct).as_word(),
        scope.get(name).as_word(),
        scope.get(predicate).as_word(),
        Word::NIL,
        scope.get(copier).as_word(),
        Word::NIL,
    ];
    let form = list(&mut scope, &runtime, &words)?;
    let input = [scope.get(form).as_word()];
    let expansion = defstruct_macro_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    let forms = form_elements(scope.context(), expansion)?;
    let mut names = Vec::new();
    for form in forms.iter().skip(1) {
        let fields = form_elements(scope.context(), *form)?;
        if fields.first() == Some(&scope.get(defun).as_word()) {
            names.push(*fields.get(1).ok_or(ObjectError::Layout)?);
        }
    }
    assert_eq!(names, vec![scope.get(constructor).as_word()]);
    assert!(!names.contains(&scope.get(pred_name).as_word()));
    assert!(!names.contains(&scope.get(copy_name).as_word()));
    Ok(())
}
