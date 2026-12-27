//! The macros that `CALL-METHOD` and `MAKE-METHOD` expand with inside an
//! effective method.

use super::*;
use ncl_object::StorageCondition;

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; an expansion allocates far fewer times than this.
const ALLOCATION_LIMIT: usize = 4096;

fn list(ctx: &mut ThreadContext, runtime: &Runtime, words: &[Word]) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let words = words
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let words = scope.root_many(&words);
    let list = scope.make_list(runtime, &words)?;
    Ok(scope.get(list).as_word())
}

fn symbol(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let symbol = scope.intern(runtime, COMMON_LISP, name)?;
    Ok(scope.get(symbol).as_word())
}

/// The elements of a list, after checking that its operator has this name.
fn operands(ctx: &ThreadContext, form: Word, operator: &str) -> Result<Vec<Word>, ObjectError> {
    let mut elements = crate::form_elements(ctx, form)?;
    assert_eq!(symbol_name_string(ctx, elements.remove(0))?, operator);
    Ok(elements)
}

/// `(MAKE-METHOD form)` is a function of the method arguments that evaluates
/// `form`; the first two arguments are the next methods and the argument list.
fn assert_make_method_function(
    ctx: &ThreadContext,
    function: Word,
    form: Word,
) -> Result<(), ObjectError> {
    let function = operands(ctx, function, "FUNCTION")?;
    let [lambda] = function.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let lambda = operands(ctx, *lambda, "LAMBDA")?;
    let [lambda_list, body] = lambda.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let raw_arguments = operands(ctx, *lambda_list, "&REST")?;
    let body = operands(ctx, *body, "LET")?;
    let [bindings, body] = body.as_slice() else {
        return Err(ObjectError::Layout);
    };
    assert_eq!(*body, form);
    let binding = ncl_object::car(ctx, *bindings)?;
    let binding = operands(ctx, binding, METHOD_ARGUMENTS_NAME)?;
    let [tail] = binding.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let tail = operands(ctx, *tail, "NTHCDR")?;
    assert_eq!(tail.first(), Some(&Word::fixnum(2)));
    assert_eq!(tail.get(1..), Some(raw_arguments.as_slice()));
    Ok(())
}

#[test]
fn make_method_expands_to_a_function_of_the_method_arguments() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        crate::register(&runtime, &mut ctx)?;
        let make_method = symbol(&mut ctx, &runtime, "MAKE-METHOD")?;
        let body = Word::fixnum(7);
        let form = list(&mut ctx, &runtime, &[make_method, body])?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = expand_make_method_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[form]),
            &mut MultipleValues::new(),
        );
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result != Err(EXHAUSTED) {
            assert!(count > 0);
            return assert_make_method_function(&ctx, result?, body);
        }
    }
    Err(EXHAUSTED)
}

/// `MAKE-METHOD` takes exactly one form.
#[test]
fn make_method_rejects_other_numbers_of_forms() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let make_method = symbol(&mut ctx, &runtime, "MAKE-METHOD")?;
    let form = Word::fixnum(7);
    for words in [vec![make_method], vec![make_method, form, form]] {
        let arguments = [list(&mut ctx, &runtime, &words)?];
        let result = expand_make_method_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        );
        assert_eq!(result, Err(ObjectError::TypeError));
    }
    Ok(())
}

/// `(CALL-METHOD method ((MAKE-METHOD form)))` invokes the method function with
/// the made method as its next method and the arguments of the generic function.
#[test]
fn call_method_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        crate::register(&runtime, &mut ctx)?;
        let invoke = runtime
            .function(&mut ctx, "NCL-MOP", "%CLOS-INVOKE-METHOD")
            .ok_or(ObjectError::UndefinedFunction)?;
        let call_method = symbol(&mut ctx, &runtime, "CALL-METHOD")?;
        let make_method = symbol(&mut ctx, &runtime, "MAKE-METHOD")?;
        let body = Word::fixnum(7);
        let method = HeapRootedWord::new(&ctx, Word::NIL)?;
        method.set(list(&mut ctx, &runtime, &[Word::NIL, Word::NIL, invoke])?);
        let next = list(&mut ctx, &runtime, &[make_method, body])?;
        let next = list(&mut ctx, &runtime, &[next])?;
        let form = list(&mut ctx, &runtime, &[call_method, method.get(), next])?;
        let arguments = Word::fixnum(9);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = expand_call_method_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[form, arguments]),
            &mut MultipleValues::new(),
        );
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result == Err(EXHAUSTED) {
            continue;
        }
        assert!(count > 0);
        let call = operands(&ctx, result?, "%CLOS-INVOKE-METHOD")?;
        let [function, next_functions, supplied] = call.as_slice() else {
            return Err(ObjectError::Layout);
        };
        let function = operands(&ctx, *function, "FUNCTION")?;
        let [alias] = function.as_slice() else {
            return Err(ObjectError::Layout);
        };
        assert_eq!(symbol_function(&ctx, *alias)?, invoke);
        let next_functions = operands(&ctx, *next_functions, "LIST")?;
        let [next_function] = next_functions.as_slice() else {
            return Err(ObjectError::Layout);
        };
        assert_make_method_function(&ctx, *next_function, body)?;
        assert_eq!(*supplied, arguments);
        return Ok(());
    }
    Err(EXHAUSTED)
}
