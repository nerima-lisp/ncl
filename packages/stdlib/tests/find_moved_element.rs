//! FIND and FIND-IF return an element that a collection moves while they run.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError, Package, Parameter,
    ParameterType, Runtime, ThreadContext, Word,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const ALLOCATING_CAR: BuiltinIdentifier =
    BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ALLOCATING-CAR"));
const ALLOCATING_CAR_PARAMETERS: &[Parameter] = &[Parameter {
    name: BuiltinName::new("ELEMENT"),
    ty: ParameterType::Any,
}];

fn last_element(ctx: &ThreadContext, list: Word) -> Result<Word, ObjectError> {
    let mut element = Word::NIL;
    let mut rest = list;
    while rest != Word::NIL {
        element = ncl_object::car(ctx, rest)?;
        rest = ncl_object::cdr(ctx, rest)?;
    }
    Ok(element)
}

/// Return the car of the element, read before the allocation that moves it.
fn allocating_car(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let first = ncl_object::car(ctx, args.required(0)?)?;
    ncl_object::make_cons(ctx, runtime, Word::NIL, Word::NIL)?;
    values.clear();
    Ok(first)
}

/// Build a list of one-element lists that hold `numbers`.
fn nested_list(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    numbers: &[i64],
) -> Result<Word, ObjectError> {
    let Some((number, rest)) = numbers.split_first() else {
        return Ok(Word::NIL);
    };
    let rest = nested_list(runtime, ctx, rest)?;
    ncl_object::with_roots(ctx, &[rest], |ctx, roots| {
        let [rest] = roots else {
            return Err(ObjectError::Layout);
        };
        let element = ncl_object::make_cons(ctx, runtime, Word::fixnum(*number), Word::NIL)?;
        ncl_object::make_cons(ctx, runtime, element, rest.get())
    })
}

/// Search a new list `((1) (3) (5) (6))` for its last element with a `:key` that
/// collects. Return whether that element moved during the search.
fn find_last_while_collecting(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    operation: &str,
    item: Word,
    key: [Word; 2],
) -> Result<bool, ObjectError> {
    let [keyword, function] = key;
    ncl_object::with_roots(ctx, &[item, keyword, function], |ctx, roots| {
        let [item, keyword, function] = roots else {
            return Err(ObjectError::Layout);
        };
        let list = nested_list(runtime, ctx, &[1, 3, 5, 6])?;
        ncl_object::with_roots(ctx, &[list], |ctx, roots| {
            let [list] = roots else {
                return Err(ObjectError::Layout);
            };
            let before = last_element(ctx, list.get())?;
            let args = [item.get(), list.get(), keyword.get(), function.get()];
            let builtin = runtime
                .function(ctx, "COMMON-LISP", operation)
                .ok_or(ObjectError::UndefinedFunction)?;
            ctx.set_gc_stress(true);
            let found = runtime.call_builtin(ctx, FunctionObject::try_from(builtin)?, &args);
            ctx.set_gc_stress(false);
            let after = last_element(ctx, list.get())?;
            assert_eq!(found, Ok(after), "{operation}");
            Ok(before != after)
        })
    })
}

#[test]
fn find_returns_the_moved_element_under_gc_stress_and_strict_forwarding() -> TestResult {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    let ctx = &mut context;
    ctx.register(&runtime)?;
    ncl_lib_numbers::register(&runtime, ctx)?;
    ncl_lib_sequences::register(&runtime, ctx)?;
    let function = runtime.register_builtin(
        ctx,
        ALLOCATING_CAR,
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: LambdaList::new(ALLOCATING_CAR_PARAMETERS, &[], None, &[], false),
                convention: BuiltinConvention::Direct(ncl_object::Arity::exact(1)),
            },
            allocating_car,
        ),
    )?;
    let evenp = runtime
        .builtin_symbol(BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("EVENP"),
        ))
        .ok_or(ObjectError::Unbound)?;
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (keyword, _) = Package::from_word(package).intern(ctx, &runtime, "KEY")?;
    // The conservative stack scan would keep in place whatever this test's
    // frames refer to.
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ncl_object::with_roots(ctx, &[evenp, keyword, function.as_word()], |ctx, roots| {
        let [evenp, keyword, function] = roots else {
            return Err(ObjectError::Layout);
        };
        for by_predicate in [false, true] {
            let mut moved = false;
            for _ in 0..8 {
                let (operation, item) = if by_predicate {
                    ("FIND-IF", evenp.get())
                } else {
                    ("FIND", Word::fixnum(6))
                };
                let key = [keyword.get(), function.get()];
                moved |= find_last_while_collecting(&runtime, ctx, operation, item, key)?;
            }
            assert!(moved, "the element never moved");
        }
        Ok(())
    })?;
    Ok(())
}
