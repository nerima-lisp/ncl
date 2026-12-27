//! Failures while building a `#(...)`, `#*` or `#nA` array reach the caller of `read`.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues,
    ObjectError, Package, Parameter, ParameterType, Runtime, StorageCondition, ThreadContext, Word,
    array_offset,
};
use ncl_reader::{
    CustomMacroKind, ReadError, ReadOptions, Readtable, StringSource, read, set_macro_character,
};

/// Bounds every sweep; reading these arrays allocates far less.
const ALLOCATION_LIMIT: usize = 256;

/// Read `text` in a fresh runtime with its allocation `count` failing.
fn read_failing_at(text: &str, count: usize) -> Result<bool, ReadError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let options = ReadOptions::standard(&mut ctx, &runtime)?;
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)
        .map_err(ObjectError::Storage)?;
    let result = read(&mut ctx, &runtime, &mut StringSource::new(text), &options);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .map_err(ObjectError::Storage)?;
    result.map(|form| form.is_some())
}

#[test]
fn array_syntax_reports_each_failed_allocation() {
    for text in ["#(1 2)", "#*101", "#2a((1 2))"] {
        let failures: Vec<_> = (0..ALLOCATION_LIMIT)
            .map(|count| read_failing_at(text, count))
            .take_while(|result| *result != Ok(true))
            .collect();
        assert!(
            (1..ALLOCATION_LIMIT).contains(&failures.len()),
            "{text}: {} failures",
            failures.len()
        );
        for (count, result) in failures.iter().enumerate() {
            assert_eq!(
                *result,
                Err(ReadError::Object(ObjectError::Storage(
                    StorageCondition::CapacityExceeded
                ))),
                "{text} failing at {count}"
            );
        }
    }
}

/// A rank-one array with a fill pointer whose metadata field `field` holds `NIL`.
fn damaged_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    field: usize,
) -> Result<Word, ObjectError> {
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::NIL,
        adjustable: false,
        fill_pointer: Some(1),
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let array = make_array(ctx, runtime, &[1], options)?;
    ctx.write_object_slot(array, array_offset::DYNAMIC_BASE + 1 + field, Word::NIL)?;
    Ok(array)
}

fn damaged_flags(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    damaged_vector(ctx, runtime, 3)
}

fn damaged_fill_pointer(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    damaged_vector(ctx, runtime, 0)
}

#[test]
fn array_contents_with_damaged_metadata_are_reported() -> Result<(), ReadError> {
    const PARAMETERS: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("STREAM"),
            ty: ParameterType::Any,
        },
        Parameter {
            name: BuiltinName::new("CHAR"),
            ty: ParameterType::Any,
        },
    ];
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_reader::register(&runtime, &mut ctx)?;
    ncl_lib_streams::register_with_context(&runtime, &mut ctx)?;
    let options = ReadOptions::standard(&mut ctx, &runtime)?;
    let root = HeapRootedWord::new(&ctx, options.readtable().object().as_word())?;
    let macros: [(char, &str, ncl_object::RustBuiltin); 2] = [
        ('!', "DAMAGED-FLAGS", damaged_flags),
        ('$', "DAMAGED-FILL-POINTER", damaged_fill_pointer),
    ];
    for (character, name, builtin) in macros {
        runtime.register_builtin(
            &mut ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::fixed(PARAMETERS),
                    convention: BuiltinConvention::Adapted,
                },
                builtin,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )?;
        let package = runtime
            .find_package(&ctx, "NCL-EXT")
            .ok_or(ObjectError::Layout)?;
        let (function, _) = Package::from_word(package).intern(&mut ctx, &runtime, name)?;
        let table = Readtable::from(ncl_readtables::Readtable::from_word(root.get()));
        set_macro_character(
            &mut ctx,
            &runtime,
            table,
            character,
            Some(function),
            CustomMacroKind::Terminating,
        )?;
    }
    for text in ["#1a!", "#1a$"] {
        let mut options = ReadOptions::standard(&mut ctx, &runtime)?;
        options.set_readtable(Readtable::from(ncl_readtables::Readtable::from_word(
            root.get(),
        )));
        let result = read(&mut ctx, &runtime, &mut StringSource::new(text), &options);
        assert_eq!(
            result,
            Err(ReadError::Object(ObjectError::Layout)),
            "{text}"
        );
    }
    Ok(())
}
