//! Reader nesting boundaries.
#![expect(clippy::unwrap_used, reason = "test fixtures")]

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError, Package, Parameter,
    ParameterType, Runtime, StorageCondition, ThreadContext, Word, make_string, set_symbol_value,
};
use ncl_reader::{ReadError, ReadOptions, read_from_string};

#[test]
fn nested_lists_quotes_and_mixed_forms_stop_at_the_limit() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let runtime = Runtime::new().unwrap();
            let mut ctx = ThreadContext::new();
            ctx.register(&runtime).unwrap();
            let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
            for kind in 0..3 {
                let input = |depth: usize| {
                    let mut text = String::new();
                    let mut closing = String::new();
                    for i in 0..depth {
                        if kind == 0 || (kind == 2 && i % 2 == 0) {
                            text.push('(');
                            closing.push(')');
                        } else {
                            text.push('\'');
                        }
                    }
                    text.push_str("nil");
                    text.push_str(&closing);
                    text
                };
                assert!(read_from_string(&mut ctx, &runtime, &input(127), &options).is_ok());
                let mut malformed = input(127);
                if kind != 1 {
                    malformed.pop();
                    assert!(read_from_string(&mut ctx, &runtime, &malformed, &options).is_err());
                }
                assert!(matches!(
                    read_from_string(&mut ctx, &runtime, &input(128), &options),
                    Err(ReadError::Object(ObjectError::Storage(
                        StorageCondition::CapacityExceeded
                    )))
                ));
                assert!(read_from_string(&mut ctx, &runtime, "nil", &options).is_ok());
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn read_from_string_builtin_returns_storage_exhaustion() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_reader::register(&runtime, &mut ctx).unwrap();
    let user = runtime
        .ensure_package(&mut ctx, "COMMON-LISP-USER")
        .unwrap();
    let cl = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let (package, _) = Package::from_word(cl)
        .intern(&mut ctx, &runtime, "*PACKAGE*")
        .unwrap();
    set_symbol_value(&mut ctx, package, user).unwrap();
    let function = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .unwrap(),
    )
    .unwrap();
    let input = format!("{}nil{}", "(".repeat(128), ")".repeat(128));
    let value = make_string(&mut ctx, &runtime, &input.chars().collect::<Vec<_>>()).unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[value, Word::TRUE]),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
}

fn read_next(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let read = runtime
        .function(ctx, "COMMON-LISP", "READ")
        .ok_or(ObjectError::Layout)?;
    let read = FunctionObject::try_from(read)?;
    runtime.call_builtin(ctx, read, &[args.get(0).ok_or(ObjectError::Layout)?])
}

const MACRO_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("CHAR"),
        ty: ParameterType::Any,
    },
];

#[test]
fn custom_reader_macro_reentry_shares_the_depth_limit() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let runtime = Runtime::new().unwrap();
            let mut ctx = ThreadContext::new();
            ctx.register(&runtime).unwrap();
            ncl_reader::register(&runtime, &mut ctx).unwrap();
            ncl_lib_streams::register_with_context(&runtime, &mut ctx).unwrap();
            let user = runtime
                .ensure_package(&mut ctx, "COMMON-LISP-USER")
                .unwrap();
            let cl = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
            let (package, _) = Package::from_word(cl)
                .intern(&mut ctx, &runtime, "*PACKAGE*")
                .unwrap();
            set_symbol_value(&mut ctx, package, user).unwrap();
            let function = runtime
                .register_builtin(
                    &mut ctx,
                    BuiltinIdentifier::new(
                        BuiltinPackage::NclExt,
                        BuiltinName::new("TEST-READ-NEXT"),
                    ),
                    BuiltinImplementation::adapted(
                        Builtin {
                            lambda_list: LambdaList::fixed(MACRO_PARAMETERS),
                            convention: BuiltinConvention::Adapted,
                        },
                        read_next,
                        |args| Ok(args.as_slice().to_vec()),
                    )
                    .with_nested_evaluation(),
                )
                .unwrap();
            let setter = runtime
                .function(&mut ctx, "COMMON-LISP", "SET-MACRO-CHARACTER")
                .unwrap();
            let setter = FunctionObject::try_from(setter).unwrap();
            runtime
                .call_builtin(
                    &mut ctx,
                    setter,
                    &[Word::character(u32::from('!')), function.as_word()],
                )
                .unwrap();
            let reader = runtime
                .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
                .unwrap();
            let reader = FunctionObject::try_from(reader).unwrap();
            let text = format!("{}nil", "!".repeat(65));
            let text = make_string(&mut ctx, &runtime, &text.chars().collect::<Vec<_>>()).unwrap();
            assert_eq!(
                runtime.call_builtin(&mut ctx, reader, &[text]),
                Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
