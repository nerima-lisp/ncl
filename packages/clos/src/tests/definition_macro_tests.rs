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

/// Whether the macro function `operator` accepts `(operator PROBE SLOT)`
/// followed by `extra` more arguments, or no argument at all for `None`.
fn accepts(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    operator: &str,
    extra: Option<usize>,
) -> Result<bool, ObjectError> {
    let names = [(COMMON_LISP, operator), ("NCL", "PROBE"), ("NCL", "SLOT")];
    let form = intern_names(scope, runtime, names)?;
    let form = make_form(scope, runtime, &form)?;
    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, operator)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let arguments = extra.map_or_else(Vec::new, |extra| {
        std::iter::once(scope.get(form).as_word())
            .chain(std::iter::repeat_n(Word::NIL, extra))
            .collect()
    });
    let result = runtime.call_builtin(scope.context_mut(), function, &arguments);
    Ok(result.is_ok())
}

#[test]
fn the_defstruct_macro_function_takes_a_form_and_an_environment() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    for (extra, accepted) in [
        (None, false),
        (Some(0), false),
        (Some(1), true),
        (Some(2), false),
    ] {
        let result = accepts(&mut scope, &runtime, "DEFSTRUCT", extra)?;
        assert_eq!(result, accepted, "{extra:?}");
    }
    Ok(())
}

const EXHAUSTED: ObjectError = ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded);
/// Bounds the sweep; an expansion allocates far fewer times than this.
const ALLOCATION_LIMIT: usize = 4096;

/// `(defgeneric probe (slot) (:method-combination operator) method)`, where
/// `method` is `(:method + (slot) slot)`, or `(:method)` when `complete` is
/// false.
fn generic_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    operator: &str,
    complete: bool,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let names = [
        (COMMON_LISP, "DEFGENERIC"),
        ("NCL", "PROBE"),
        ("NCL", "SLOT"),
        ("KEYWORD", "METHOD-COMBINATION"),
        (COMMON_LISP, operator),
        ("KEYWORD", "METHOD"),
        (COMMON_LISP, "+"),
    ];
    let [
        defgeneric,
        name,
        variable,
        combination,
        operator,
        method,
        plus,
    ] = intern_names(scope, runtime, names)?;
    let lambda_list = make_form(scope, runtime, &[variable])?;
    let combination = make_form(scope, runtime, &[combination, operator])?;
    let method = if complete {
        make_form(scope, runtime, &[method, plus, lambda_list, variable])?
    } else {
        make_form(scope, runtime, &[method])?
    };
    make_form(
        scope,
        runtime,
        &[defgeneric, name, lambda_list, combination, method],
    )
}

/// The operator of the expansion of `form`.
fn expansion_operator<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
) -> Result<String, ObjectError> {
    let input = [scope.get(form).as_word()];
    let expansion = defgeneric_macro_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    let operator = car(scope.context(), expansion)?;
    symbol_name_string(scope.context(), operator)
}

/// Fails each allocation of an expansion in turn until none is left to fail.
#[test]
fn an_exhausted_heap_is_not_a_malformed_generic_definition() -> Result<(), ObjectError> {
    let cases = [
        ("+", true, "PROGN"),
        ("CAR", true, "%CLOS-DEFINITION-ERROR"),
        ("+", false, "%CLOS-DEFINITION-ERROR"),
    ];
    for (operator, complete, expected) in cases {
        let mut finished = None;
        for count in 0..ALLOCATION_LIMIT {
            let (runtime, mut ctx) = setup()?;
            let mut scope = Scope::new(&mut ctx);
            let form = generic_form(&mut scope, &runtime, operator, complete)?;
            scope
                .context_mut()
                .thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = expansion_operator(&mut scope, &runtime, form);
            scope
                .context_mut()
                .thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            if result != Err(EXHAUSTED) {
                finished = Some((count, result?));
                break;
            }
        }
        let (count, result) = finished.ok_or(EXHAUSTED)?;
        assert_eq!(result, expected, "after {count} allocations");
        assert!(count > 0);
    }
    Ok(())
}
