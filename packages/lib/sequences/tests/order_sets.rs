//! Tests for Common Lisp ordered set builtins.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError, Package,
    Parameter, ParameterType, Runtime, ThreadContext, Word,
};

const ORDER_SET_TEST_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("LEFT"),
        ty: ParameterType::Fixnum,
    },
    Parameter {
        name: BuiltinName::new("RIGHT"),
        ty: ParameterType::Fixnum,
    },
];
const ONE_ANY_PARAMETER: &[Parameter] = &[Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
}];

const GREATER_IDENTIFIER: BuiltinIdentifier = BuiltinIdentifier::new(
    BuiltinPackage::NclTest,
    BuiltinName::new("ORDER-SET-GREATER"),
);
const GREATER_EQUAL_IDENTIFIER: BuiltinIdentifier = BuiltinIdentifier::new(
    BuiltinPackage::NclTest,
    BuiltinName::new("ORDER-SET-GREATER-EQUAL"),
);
const LESS_IDENTIFIER: BuiltinIdentifier =
    BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ORDER-SET-LESS"));
const NOT_EQUAL_IDENTIFIER: BuiltinIdentifier = BuiltinIdentifier::new(
    BuiltinPackage::NclTest,
    BuiltinName::new("ORDER-SET-NOT-EQUAL"),
);

type Predicate = for<'a> fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'a>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn compare_fixnums(
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    predicate: impl FnOnce(i64, i64) -> bool,
) -> Result<Word, ObjectError> {
    let left = args
        .required(0)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    let right = args
        .required(1)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    values.clear();
    Ok(if predicate(left, right) {
        Word::TRUE
    } else {
        Word::NIL
    })
}

fn greater_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, right| left > right)
}

fn less_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, right| left < right)
}

fn greater_equal_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, right| left >= right)
}

fn not_equal_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, right| left != right)
}

fn false_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |_, _| false)
}

fn first_is_two_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, _| left == 2)
}

fn first_is_three_predicate(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    compare_fixnums(args, values, |left, _| left == 3)
}

fn register_predicate(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    identifier: BuiltinIdentifier,
    implementation: Predicate,
) -> Result<Word, ObjectError> {
    Ok(runtime
        .register_builtin(
            ctx,
            identifier,
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(ORDER_SET_TEST_PARAMETERS),
                    convention: BuiltinConvention::Direct(Arity::exact(2)),
                },
                implementation,
            ),
        )?
        .as_word())
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let rooted_args = roots.iter().map(|root| **root).collect::<Vec<_>>();
        runtime.call_builtin(ctx, function, &rooted_args)
    })
}

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    Ok(symbol)
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, values: &[Word]) -> Result<Word, ObjectError> {
    let mut result = Word::NIL;
    for &value in values.iter().rev() {
        result = ncl_object::make_cons(ctx, runtime, value, result)?;
    }
    Ok(result)
}

fn assert_list(
    ctx: &ThreadContext,
    mut actual: Word,
    expected: &[Word],
) -> Result<(), ObjectError> {
    for &value in expected {
        assert!(actual.is_cons());
        assert_eq!(ncl_object::car(ctx, actual)?, value);
        actual = ncl_object::cdr(ctx, actual)?;
    }
    assert_eq!(actual, Word::NIL);
    Ok(())
}

fn assert_number_set(
    ctx: &ThreadContext,
    mut actual: Word,
    expected: &[i64],
) -> Result<(), ObjectError> {
    let mut values = Vec::new();
    while actual.is_cons() {
        let value = ncl_object::car(ctx, actual)?;
        values.push(value.as_fixnum().ok_or(ObjectError::TypeError)?);
        actual = ncl_object::cdr(ctx, actual)?;
    }
    assert_eq!(actual, Word::NIL);
    values.sort_unstable();
    assert_eq!(values, expected);
    Ok(())
}

fn record(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    key: i64,
    tag: i64,
) -> Result<Word, ObjectError> {
    ncl_object::make_cons(ctx, runtime, Word::fixnum(key), Word::fixnum(tag))
}

fn car_function(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", "CAR")
        .ok_or(ObjectError::UndefinedFunction)?;
    Ok(FunctionObject::try_from(function)?.as_word())
}

fn allocating_identity(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    ncl_object::with_roots(ctx, &[value], |ctx, roots| {
        ncl_object::make_cons(ctx, runtime, Word::NIL, Word::NIL)?;
        values.clear();
        Ok(**roots.first().ok_or(ObjectError::Layout)?)
    })
}

fn allocating_less(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let left = args
        .required(0)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    let right = args
        .required(1)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    ncl_object::make_cons(ctx, runtime, Word::NIL, Word::NIL)?;
    values.clear();
    Ok(if left < right { Word::TRUE } else { Word::NIL })
}

fn allocating_identity_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Word, ObjectError> {
    Ok(runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::NclTest,
                BuiltinName::new("ALLOCATING-IDENTITY"),
            ),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(ONE_ANY_PARAMETER),
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                },
                allocating_identity,
            ),
        )?
        .as_word())
}

#[test]
fn membership_preserves_search_item_across_key_gc() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut key_fn = allocating_identity_function(&mut ctx, &runtime)?;
    let function_root = ncl_object::push_root(&mut ctx, &mut key_fn);
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut target = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(7), Word::NIL)?;
    let target_root = ncl_object::push_root(&mut ctx, &mut target);
    let mut list = list(&mut ctx, &runtime, &[Word::fixnum(0), target])?;
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(&runtime, &mut ctx, "MEMBER", &[target, list, key, key_fn])?;
    assert_eq!(result, ncl_object::cdr(&ctx, list)?);
    assert_eq!(ncl_object::car(&ctx, result)?, target);
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    for root in [list_root, target_root, key_root, function_root] {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn predicate_list_searches_keep_cursors_during_key_gc() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut key_fn = allocating_identity_function(&mut ctx, &runtime)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key_fn));
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut predicate = runtime
        .function(&mut ctx, "COMMON-LISP", "LISTP")
        .ok_or(ObjectError::UndefinedFunction)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut predicate));
    let mut list = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::NIL])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut list));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        "MEMBER-IF",
        &[predicate, list, key, key_fn],
    )?;
    assert_eq!(result, ncl_object::cdr(&ctx, list)?);
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn association_and_membership_key_only_sequence_elements() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut first = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first));
    let mut second = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut second));
    let mut pair = ncl_object::make_cons(&mut ctx, &runtime, first, second)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut pair));
    let mut alist = list(&mut ctx, &runtime, &[pair])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut alist));
    let mut elements = list(&mut ctx, &runtime, &[first])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut elements));
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut car = car_function(&mut ctx, &runtime)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "ASSOC",
            &[Word::fixnum(1), alist, key, car]
        )?,
        pair
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "RASSOC",
            &[Word::fixnum(2), alist, key, car]
        )?,
        pair
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER",
            &[Word::fixnum(1), elements, key, car]
        )?,
        elements
    );
    let invalid = list(&mut ctx, &runtime, &[Word::fixnum(4)])?;
    assert!(matches!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER",
            &[Word::fixnum(4), invalid, key, car]
        ),
        Err(ObjectError::TypeError)
    ));
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn predicate_list_searches_return_the_first_matching_entry() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut predicate = runtime
        .function(&mut ctx, "COMMON-LISP", "LISTP")
        .ok_or(ObjectError::UndefinedFunction)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut predicate));
    let mut first = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first));
    let mut second = ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::fixnum(2))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut second));
    let mut alist = list(&mut ctx, &runtime, &[Word::NIL, first, second])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut alist));
    let mut sequence = list(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::NIL, Word::fixnum(2)],
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut sequence));
    assert_eq!(
        call(&runtime, &mut ctx, "ASSOC-IF", &[predicate, alist])?,
        second
    );
    assert_eq!(
        call(&runtime, &mut ctx, "ASSOC-IF-NOT", &[predicate, alist])?,
        first
    );
    assert_eq!(
        call(&runtime, &mut ctx, "RASSOC-IF", &[predicate, alist])?,
        first
    );
    assert_eq!(
        call(&runtime, &mut ctx, "RASSOC-IF-NOT", &[predicate, alist])?,
        second
    );
    assert_eq!(
        call(&runtime, &mut ctx, "MEMBER-IF", &[predicate, sequence])?,
        ncl_object::cdr(&ctx, sequence)?
    );
    assert_eq!(
        call(&runtime, &mut ctx, "MEMBER-IF-NOT", &[predicate, sequence])?,
        sequence
    );
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn predicate_list_searches_parse_key_and_keyword_controls() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut predicate = runtime
        .function(&mut ctx, "COMMON-LISP", "CONSP")
        .ok_or(ObjectError::UndefinedFunction)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut predicate));
    let mut car = car_function(&mut ctx, &runtime)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut allow));
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut unknown));
    let mut item = ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::fixnum(1))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut item));
    let mut sequence = list(&mut ctx, &runtime, &[item])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut sequence));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, sequence, key, car, key, Word::NIL]
        )?,
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, sequence, unknown, Word::TRUE, allow, Word::TRUE]
        )?,
        sequence
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, sequence, unknown, Word::TRUE]
        )
        .is_err()
    );
    assert!(call(&runtime, &mut ctx, "MEMBER-IF", &[predicate, sequence, key]).is_err());
    assert!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, sequence, Word::fixnum(1), Word::NIL]
        )
        .is_err()
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, Word::fixnum(1)]
        )
        .is_err()
    );
    let mut invalid = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut invalid));
    assert!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER-IF",
            &[predicate, invalid, key, car]
        )
        .is_err()
    );
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn tree_equal_compares_structure_and_atomic_leaves() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut left = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(3))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut left));
    let mut same = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(3))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut same));
    let mut greater = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(2), Word::fixnum(4))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut greater));
    let mut less = register_predicate(&runtime, &mut ctx, LESS_IDENTIFIER, less_predicate)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut less));
    let mut test = keyword(&mut ctx, &runtime, "TEST")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test));
    assert_eq!(
        call(&runtime, &mut ctx, "TREE-EQUAL", &[left, same])?,
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, "TREE-EQUAL", &[left, greater])?,
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, "TREE-EQUAL", &[left, Word::fixnum(1)])?,
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, greater, test, less]
        )?,
        Word::TRUE
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[greater, left, test, less]
        )?,
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, greater, test, less, test, Word::NIL]
        )?,
        Word::TRUE
    );
    let mut test_not = keyword(&mut ctx, &runtime, "TEST-NOT")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[greater, left, test_not, less]
        )?,
        Word::TRUE
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, same, test, less, test_not, less]
        )
        .is_err()
    );
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut unknown));
    let mut allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut allow));
    assert!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, same, unknown, Word::TRUE]
        )
        .is_err()
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, same, unknown, Word::TRUE, allow, Word::TRUE]
        )?,
        Word::TRUE
    );
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn tree_equal_roots_pending_branches_during_callback_gc() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut left_tail =
        ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(3), Word::fixnum(4))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut left_tail));
    let mut right_tail =
        ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(5), Word::fixnum(6))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut right_tail));
    let mut left = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), left_tail)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut left));
    let mut right = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(2), right_tail)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut right));
    let mut test = keyword(&mut ctx, &runtime, "TEST")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test));
    let identifier = BuiltinIdentifier::new(
        BuiltinPackage::NclTest,
        BuiltinName::new("TREE-ALLOCATING-LESS"),
    );
    let mut function = register_predicate(&runtime, &mut ctx, identifier, allocating_less)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut function));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "TREE-EQUAL",
            &[left, right, test, function]
        )?,
        Word::TRUE
    );
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn tree_equal_handles_deep_finite_trees() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut left = Word::NIL;
    let left_root = ncl_object::push_root(&mut ctx, &mut left);
    let mut right = Word::NIL;
    let right_root = ncl_object::push_root(&mut ctx, &mut right);
    for _ in 0..100 {
        left = ncl_object::make_cons(&mut ctx, &runtime, left, Word::NIL)?;
        right = ncl_object::make_cons(&mut ctx, &runtime, right, Word::NIL)?;
    }
    assert_eq!(
        call(&runtime, &mut ctx, "TREE-EQUAL", &[left, right])?,
        Word::TRUE
    );
    assert!(ncl_object::pop_root(&mut ctx, right_root));
    assert!(ncl_object::pop_root(&mut ctx, left_root));
    Ok(())
}

#[test]
fn destructive_set_operations_reuse_cons_cells() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    for (name, expected) in [
        ("NINTERSECTION", vec![2]),
        ("NSET-DIFFERENCE", vec![1, 3]),
        ("NUNION", vec![1, 2, 3, 4]),
        ("NSET-EXCLUSIVE-OR", vec![1, 3, 4]),
    ] {
        let mut roots = Vec::new();
        let mut left = list(
            &mut ctx,
            &runtime,
            &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
        )?;
        roots.push(ncl_object::push_root(&mut ctx, &mut left));
        let mut left_second = ncl_object::cdr(&ctx, left)?;
        roots.push(ncl_object::push_root(&mut ctx, &mut left_second));
        let mut left_third = ncl_object::cdr(&ctx, left_second)?;
        roots.push(ncl_object::push_root(&mut ctx, &mut left_third));
        let mut right = list(&mut ctx, &runtime, &[Word::fixnum(2), Word::fixnum(4)])?;
        roots.push(ncl_object::push_root(&mut ctx, &mut right));
        let mut right_second = ncl_object::cdr(&ctx, right)?;
        roots.push(ncl_object::push_root(&mut ctx, &mut right_second));
        let result = call(&runtime, &mut ctx, name, &[left, right])?;
        assert_number_set(&ctx, result, &expected)?;
        let mut cursor = result;
        while cursor != Word::NIL {
            assert!([left, left_second, left_third, right, right_second].contains(&cursor));
            cursor = ncl_object::cdr(&ctx, cursor)?;
        }
        if name == "NINTERSECTION" || name == "NSET-DIFFERENCE" {
            assert_list(&ctx, right, &[Word::fixnum(2), Word::fixnum(4)])?;
        }
        while let Some(root) = roots.pop() {
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
    Ok(())
}

#[test]
fn destructive_set_options_preserve_argument_order_and_errors() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut less = register_predicate(&runtime, &mut ctx, LESS_IDENTIFIER, less_predicate)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut less));
    let mut test = keyword(&mut ctx, &runtime, "TEST")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test));
    let mut test_not = keyword(&mut ctx, &runtime, "TEST-NOT")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not));
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut car = car_function(&mut ctx, &runtime)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut unknown));
    let mut allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut allow));
    assert!(
        call(
            &runtime,
            &mut ctx,
            "NUNION",
            &[Word::NIL, Word::NIL, unknown, Word::TRUE]
        )
        .is_err()
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "NUNION",
            &[Word::NIL, Word::NIL, unknown, Word::TRUE, allow, Word::TRUE]
        )?,
        Word::NIL
    );
    assert!(call(&runtime, &mut ctx, "NUNION", &[Word::NIL, Word::NIL, key]).is_err());
    let numbers = [1, 2, 3].map(Word::fixnum);
    let mut first = list(&mut ctx, &runtime, &numbers)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first));
    let mut second = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut second));
    let result = call(
        &runtime,
        &mut ctx,
        "NSET-DIFFERENCE",
        &[first, second, test, less],
    )?;
    assert_number_set(&ctx, result, &[2, 3])?;
    let mut other = list(&mut ctx, &runtime, &numbers)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut other));
    let result = call(
        &runtime,
        &mut ctx,
        "NINTERSECTION",
        &[other, second, test_not, less],
    )?;
    assert_number_set(&ctx, result, &[2, 3])?;
    let mut record_a = record(&mut ctx, &runtime, 1, 10)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut record_a));
    let mut record_b = record(&mut ctx, &runtime, 2, 20)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut record_b));
    let mut record_c = record(&mut ctx, &runtime, 2, 30)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut record_c));
    let mut records = list(&mut ctx, &runtime, &[record_a, record_b])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut records));
    let mut candidates = list(&mut ctx, &runtime, &[record_c])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut candidates));
    let result = call(
        &runtime,
        &mut ctx,
        "NINTERSECTION",
        &[records, candidates, key, car],
    )?;
    assert_list(&ctx, result, &[record_b])?;
    let mut invalid = list(&mut ctx, &runtime, &[record_c])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut invalid));
    let mut unchanged = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut unchanged));
    assert!(
        call(
            &runtime,
            &mut ctx,
            "NINTERSECTION",
            &[unchanged, invalid, test, less]
        )
        .is_err()
    );
    assert_list(&ctx, unchanged, &[Word::fixnum(1), Word::fixnum(2)])?;
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn destructive_set_operations_handle_shared_input_cells() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut test = keyword(&mut ctx, &runtime, "TEST")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut test));
    let mut first_is_two = register_predicate(
        &runtime,
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("FIRST-IS-TWO")),
        first_is_two_predicate,
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first_is_two));
    let mut never = register_predicate(
        &runtime,
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ALWAYS-FALSE")),
        false_predicate,
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut never));
    let mut first = list(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first));
    let mut second = ncl_object::cdr(&ctx, first)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut second));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        "NINTERSECTION",
        &[first, second, test, first_is_two],
    )?;
    assert_number_set(&ctx, result, &[2])?;
    assert_list(&ctx, second, &[Word::fixnum(2), Word::fixnum(3)])?;
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    let mut first_is_three = register_predicate(
        &runtime,
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("FIRST-IS-THREE")),
        first_is_three_predicate,
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut first_is_three));
    let mut other = list(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    )?;
    roots.push(ncl_object::push_root(&mut ctx, &mut other));
    let mut other_tail = ncl_object::cdr(&ctx, other)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut other_tail));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        "NSET-DIFFERENCE",
        &[other, other_tail, test, first_is_three],
    )?;
    assert_number_set(&ctx, result, &[1, 2])?;
    assert_list(&ctx, other_tail, &[Word::fixnum(2), Word::fixnum(3)])?;
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    for name in ["NUNION", "NSET-EXCLUSIVE-OR"] {
        let mut shared = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
        let root = ncl_object::push_root(&mut ctx, &mut shared);
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        let result = call(&runtime, &mut ctx, name, &[shared, shared, test, never])?;
        assert_number_set(&ctx, result, &[1, 1, 2, 2])?;
        ctx.set_gc_stress(false);
        ctx.set_strict_forwarding(false);
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn list_search_and_set_keywords_respect_position_and_first_occurrence() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let mut roots = Vec::new();
    let mut key = keyword(&mut ctx, &runtime, "KEY")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut unknown));
    let mut allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS")?;
    roots.push(ncl_object::push_root(&mut ctx, &mut allow));
    let mut car = car_function(&mut ctx, &runtime)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut pair = ncl_object::make_cons(&mut ctx, &runtime, key, Word::fixnum(2))?;
    roots.push(ncl_object::push_root(&mut ctx, &mut pair));
    let mut alist = list(&mut ctx, &runtime, &[pair])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut alist));
    assert_eq!(call(&runtime, &mut ctx, "ASSOC", &[key, alist])?, pair);
    let mut record = record(&mut ctx, &runtime, 1, 2)?;
    roots.push(ncl_object::push_root(&mut ctx, &mut record));
    let mut list = list(&mut ctx, &runtime, &[record])?;
    roots.push(ncl_object::push_root(&mut ctx, &mut list));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER",
            &[Word::fixnum(1), list, key, car, key, Word::NIL]
        )?,
        list
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER",
            &[Word::fixnum(1), list, unknown, Word::TRUE]
        )
        .is_err()
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "MEMBER",
            &[record, list, unknown, Word::TRUE, allow, Word::TRUE]
        )?,
        list
    );
    while let Some(root) = roots.pop() {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}

#[test]
fn registered_sort_writes_vectors_and_stable_sort_keeps_equal_keys_in_order() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let less = register_predicate(&runtime, &mut ctx, LESS_IDENTIFIER, less_predicate)?;

    let values = [3, 1, 2].map(Word::fixnum);
    let vector = ncl_object::make_simple_vector(&mut ctx, &runtime, &values)?;
    let sorted = call(&runtime, &mut ctx, "SORT", &[vector, less])?;
    assert_eq!(sorted, vector);
    assert_eq!(ncl_object::simple_vector_length(&ctx, sorted), Ok(3));
    assert_eq!(
        (0..3)
            .map(|index| ncl_object::simple_vector_ref(&ctx, sorted, index))
            .collect::<Result<Vec<_>, _>>()?,
        [1, 2, 3].map(Word::fixnum)
    );

    let empty_vector = ncl_object::make_simple_vector(&mut ctx, &runtime, &[])?;
    assert_eq!(
        call(&runtime, &mut ctx, "SORT", &[empty_vector, less])?,
        empty_vector
    );

    let records = [
        record(&mut ctx, &runtime, 2, 10)?,
        record(&mut ctx, &runtime, 1, 20)?,
        record(&mut ctx, &runtime, 2, 30)?,
        record(&mut ctx, &runtime, 1, 40)?,
    ];
    let sequence = list(&mut ctx, &runtime, &records)?;
    let key = car_function(&mut ctx, &runtime)?;
    let key_option = keyword(&mut ctx, &runtime, "KEY")?;
    let sorted = call(
        &runtime,
        &mut ctx,
        "STABLE-SORT",
        &[sequence, less, key_option, key],
    )?;
    assert_list(
        &ctx,
        sorted,
        &[records[1], records[3], records[0], records[2]],
    )?;
    Ok(())
}

#[test]
fn registered_sort_terminates_when_the_predicate_accepts_equal_elements() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let greater_equal = register_predicate(
        &runtime,
        &mut ctx,
        GREATER_EQUAL_IDENTIFIER,
        greater_equal_predicate,
    )?;
    let values = list(&mut ctx, &runtime, &[1, 2, 1].map(Word::fixnum))?;
    let sorted = call(&runtime, &mut ctx, "SORT", &[values, greater_equal])?;
    assert_list(&ctx, sorted, &[2, 1, 1].map(Word::fixnum))?;
    Ok(())
}

#[test]
fn registered_set_operations_obey_test_key_and_test_not_options() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let greater_equal = register_predicate(
        &runtime,
        &mut ctx,
        GREATER_EQUAL_IDENTIFIER,
        greater_equal_predicate,
    )?;
    let not_equal = register_predicate(
        &runtime,
        &mut ctx,
        NOT_EQUAL_IDENTIFIER,
        not_equal_predicate,
    )?;
    let test = keyword(&mut ctx, &runtime, "TEST")?;
    let test_not = keyword(&mut ctx, &runtime, "TEST-NOT")?;
    let key_option = keyword(&mut ctx, &runtime, "KEY")?;
    let key = car_function(&mut ctx, &runtime)?;

    let left_records = [
        record(&mut ctx, &runtime, 1, 11)?,
        record(&mut ctx, &runtime, 4, 44)?,
    ];
    let right_records = [
        record(&mut ctx, &runtime, 3, 33)?,
        record(&mut ctx, &runtime, 2, 22)?,
    ];
    let left = list(&mut ctx, &runtime, &left_records)?;
    let right = list(&mut ctx, &runtime, &right_records)?;
    let difference = call(
        &runtime,
        &mut ctx,
        "SET-DIFFERENCE",
        &[left, right, key_option, key, test, greater_equal],
    )?;
    assert_list(&ctx, difference, &[left_records[0]])?;

    let left = list(&mut ctx, &runtime, &[Word::fixnum(2), Word::fixnum(2)])?;
    let right = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    let intersection = call(&runtime, &mut ctx, "INTERSECTION", &[left, right])?;
    assert_number_set(&ctx, intersection, &[2, 2])?;

    let subset = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    let superset = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    assert_eq!(
        call(&runtime, &mut ctx, "SUBSETP", &[subset, superset])?,
        Word::TRUE
    );

    let existing = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    assert_eq!(
        call(&runtime, &mut ctx, "ADJOIN", &[Word::fixnum(2), existing],)?,
        existing
    );

    let left = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    let right = list(&mut ctx, &runtime, &[Word::fixnum(2), Word::fixnum(3)])?;
    let union = call(
        &runtime,
        &mut ctx,
        "UNION",
        &[left, right, test_not, not_equal],
    )?;
    assert_number_set(&ctx, union, &[1, 2, 3])?;

    let left = list(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(4)],
    )?;
    let right = list(
        &mut ctx,
        &runtime,
        &[Word::fixnum(2), Word::fixnum(3), Word::fixnum(4)],
    )?;
    let exclusive_or = call(&runtime, &mut ctx, "SET-EXCLUSIVE-OR", &[left, right])?;
    assert_number_set(&ctx, exclusive_or, &[1, 3])?;

    let values = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    let union_with_nil = call(&runtime, &mut ctx, "UNION", &[Word::NIL, values])?;
    assert_number_set(&ctx, union_with_nil, &[1, 2])?;
    let values = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    let union_with_nil = call(&runtime, &mut ctx, "UNION", &[values, Word::NIL])?;
    assert_number_set(&ctx, union_with_nil, &[1, 2])?;
    Ok(())
}

#[test]
fn registered_union_passes_list_one_element_before_list_two_element_to_test() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let greater = register_predicate(&runtime, &mut ctx, GREATER_IDENTIFIER, greater_predicate)?;
    let test = keyword(&mut ctx, &runtime, "TEST")?;
    let left = list(&mut ctx, &runtime, &[Word::fixnum(3)])?;
    let right = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;

    let union = call(&runtime, &mut ctx, "UNION", &[left, right, test, greater])?;
    assert_number_set(&ctx, union, &[3])?;
    Ok(())
}

#[test]
fn registered_set_membership_does_not_test_a_candidate_against_itself() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let greater = register_predicate(&runtime, &mut ctx, GREATER_IDENTIFIER, greater_predicate)?;
    let test = keyword(&mut ctx, &runtime, "TEST")?;

    let left = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let right = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    let difference = call(
        &runtime,
        &mut ctx,
        "SET-DIFFERENCE",
        &[left, right, test, greater],
    )?;
    assert_list(&ctx, difference, &[Word::fixnum(1)])?;

    let left = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let right = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    let exclusive_or = call(
        &runtime,
        &mut ctx,
        "SET-EXCLUSIVE-OR",
        &[left, right, test, greater],
    )?;
    assert_number_set(&ctx, exclusive_or, &[1, 2])?;
    Ok(())
}

#[test]
fn registered_order_set_options_reject_incomplete_calls() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let values = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let key = keyword(&mut ctx, &runtime, "KEY")?;

    assert!(matches!(
        call(&runtime, &mut ctx, "UNION", &[values]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        call(&runtime, &mut ctx, "UNION", &[values, Word::NIL, key]),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn registered_set_operations_propagate_key_and_predicate_errors() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let less = register_predicate(&runtime, &mut ctx, LESS_IDENTIFIER, less_predicate)?;
    let key_option = keyword(&mut ctx, &runtime, "KEY")?;
    let test = keyword(&mut ctx, &runtime, "TEST")?;
    let test_not = keyword(&mut ctx, &runtime, "TEST-NOT")?;
    let key = car_function(&mut ctx, &runtime)?;

    let numbers = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let other_numbers = list(&mut ctx, &runtime, &[Word::fixnum(2)])?;
    assert!(
        call(
            &runtime,
            &mut ctx,
            "UNION",
            &[numbers, other_numbers, key_option, key]
        )
        .is_err()
    );

    let pair = record(&mut ctx, &runtime, 1, 11)?;
    let pairs = list(&mut ctx, &runtime, &[pair])?;
    assert!(
        call(
            &runtime,
            &mut ctx,
            "UNION",
            &[pairs, other_numbers, key_option, key]
        )
        .is_err()
    );

    let more_pairs = list(&mut ctx, &runtime, &[pair])?;
    assert!(
        call(
            &runtime,
            &mut ctx,
            "UNION",
            &[pairs, more_pairs, test, less]
        )
        .is_err()
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "UNION",
            &[pairs, more_pairs, test_not, less]
        )
        .is_err()
    );

    assert!(call(&runtime, &mut ctx, "UNION", &[Word::fixnum(5), numbers]).is_err());
    assert!(call(&runtime, &mut ctx, "UNION", &[numbers, Word::fixnum(5)]).is_err());
    Ok(())
}

#[test]
fn registered_sort_propagates_sequence_key_and_predicate_errors() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let less = register_predicate(&runtime, &mut ctx, LESS_IDENTIFIER, less_predicate)?;
    let key_option = keyword(&mut ctx, &runtime, "KEY")?;
    let key = car_function(&mut ctx, &runtime)?;

    assert!(call(&runtime, &mut ctx, "SORT", &[Word::fixnum(5), less]).is_err());

    let numbers = list(&mut ctx, &runtime, &[Word::fixnum(2), Word::fixnum(1)])?;
    assert!(
        call(
            &runtime,
            &mut ctx,
            "SORT",
            &[numbers, less, key_option, key]
        )
        .is_err()
    );

    let first = record(&mut ctx, &runtime, 2, 10)?;
    let second = record(&mut ctx, &runtime, 1, 20)?;
    let pairs = list(&mut ctx, &runtime, &[first, second])?;
    assert!(call(&runtime, &mut ctx, "SORT", &[pairs, less]).is_err());
    Ok(())
}

#[test]
fn pairlis_keeps_remaining_lists_across_allocation_gc() -> TestResult {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let numbers = |first: i64| (first..first + 4).map(Word::fixnum).collect::<Vec<_>>();
    let mut keys = list(&mut ctx, &runtime, &numbers(1))?;
    let keys_root = ncl_object::push_root(&mut ctx, &mut keys);
    let mut data = list(&mut ctx, &runtime, &numbers(11))?;
    let data_root = ncl_object::push_root(&mut ctx, &mut data);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut result = call(&runtime, &mut ctx, "PAIRLIS", &[keys, data])?;
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    for expected in (0..4).rev() {
        let pair = ncl_object::car(&ctx, result)?;
        assert_eq!(ncl_object::car(&ctx, pair)?, Word::fixnum(1 + expected));
        assert_eq!(ncl_object::cdr(&ctx, pair)?, Word::fixnum(11 + expected));
        result = ncl_object::cdr(&ctx, result)?;
    }
    assert_eq!(result, Word::NIL);
    for root in [data_root, keys_root] {
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    Ok(())
}
