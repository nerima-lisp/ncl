use super::*;

#[path = "definition_failure_tests.rs"]
mod definition_failure_tests;

#[path = "definition_shape_tests.rs"]
mod definition_shape_tests;

#[path = "defstruct_constructor_tests.rs"]
mod defstruct_constructor_tests;

#[path = "defstruct_failure_tests.rs"]
mod defstruct_failure_tests;

#[path = "defstruct_flat_option_tests.rs"]
mod defstruct_flat_option_tests;

#[path = "defstruct_option_shape_tests.rs"]
mod defstruct_option_shape_tests;

#[path = "helper_failure_tests.rs"]
mod helper_failure_tests;

#[path = "defstruct_typed_tests.rs"]
mod defstruct_typed_tests;

#[test]
fn defstruct_header_predicate_and_copier_options() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let defun = scope.intern(&runtime, COMMON_LISP, "DEFUN")?;
    let name = scope.intern(&runtime, "NCL", "OPTIONS-TEST")?;
    let predicate = scope.intern(&runtime, "KEYWORD", "PREDICATE")?;
    let copier = scope.intern(&runtime, "KEYWORD", "COPIER")?;
    let custom = scope.intern(&runtime, "NCL", "CUSTOM")?;
    let constructor = scope.intern(&runtime, "NCL", "MAKE-OPTIONS-TEST")?;
    let default_predicate = scope.intern(&runtime, "NCL", "OPTIONS-TEST-P")?;
    let default_copier = scope.intern(&runtime, "NCL", "COPY-OPTIONS-TEST")?;
    for enabled in [false, true] {
        let value = if enabled {
            scope.get(custom).as_word()
        } else {
            Word::NIL
        };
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
        let expansion = defstruct_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        )?;
        let forms = form_elements(scope.context(), expansion)?;
        let mut definitions = Vec::new();
        for form in forms.iter().skip(1) {
            let fields = form_elements(scope.context(), *form)?;
            if fields.first() == Some(&scope.get(defun).as_word()) {
                definitions.push(*fields.get(1).ok_or(ObjectError::Layout)?);
            }
        }
        let custom_count = definitions
            .iter()
            .filter(|name| **name == scope.get(custom).as_word())
            .count();
        assert!(definitions.contains(&scope.get(constructor).as_word()));
        assert!(!definitions.contains(&scope.get(default_predicate).as_word()));
        assert!(!definitions.contains(&scope.get(default_copier).as_word()));
        assert_eq!(custom_count, if enabled { 2 } else { 0 });
        assert_eq!(definitions.len(), if enabled { 3 } else { 1 });
    }
    Ok(())
}
