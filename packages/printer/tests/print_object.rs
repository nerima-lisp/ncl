//! How the printer builtins treat a `PRINT-OBJECT` function, `*TERMINAL-IO*`
//! and objects that cannot be printed readably.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin output.")]

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError, Package,
    Parameter, ParameterType, Runtime, ThreadContext, Word,
};

const PRINT_OBJECT_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("OBJECT"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
];

fn printing_method(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let writer = function(runtime, ctx, "WRITE-CHAR");
    runtime.call_builtin(
        ctx,
        writer,
        &[Word::character(u32::from('m')), args.required(1)?],
    )
}

const fn method_without_applicable_primary(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::UndefinedFunction)
}

const fn failing_method(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

fn function(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap()
}

fn printer_runtime() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn output(runtime: &Runtime, ctx: &mut ThreadContext, stream: Word) -> String {
    let reader = function(runtime, ctx, "GET-OUTPUT-STREAM-STRING");
    let string = runtime.call_builtin(ctx, reader, &[stream]).unwrap();
    let length = ncl_object::string_length(ctx, string).unwrap();
    (0..length)
        .map(|index| ncl_object::string_ref(ctx, string, index).unwrap())
        .collect()
}

/// `PRIN1` a structure without a structure class while `PRINT-OBJECT` is `method`.
fn print_structure_with(method: ncl_object::RustBuiltin) -> (Result<(), ObjectError>, String) {
    let (runtime, mut ctx) = printer_runtime();
    runtime
        .register_builtin(
            &mut ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("PRINT-OBJECT")),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(PRINT_OBJECT_PARAMETERS),
                    convention: BuiltinConvention::Direct(Arity::exact(2)),
                },
                method,
            ),
        )
        .unwrap();
    let layout = runtime.register_structure_layout(0).unwrap();
    let mut structure = ncl_object::make_structure(&mut ctx, &runtime, layout, &[]).unwrap();
    let structure_root = ncl_object::push_root(&mut ctx, &mut structure);
    let constructor = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let mut stream = runtime.call_builtin(&mut ctx, constructor, &[]).unwrap();
    let stream_root = ncl_object::push_root(&mut ctx, &mut stream);
    let prin1 = function(&runtime, &mut ctx, "PRIN1");
    let result = runtime
        .call_builtin(&mut ctx, prin1, &[structure, stream])
        .map(drop);
    let text = output(&runtime, &mut ctx, stream);
    assert!(ncl_object::pop_root(&mut ctx, stream_root));
    assert!(ncl_object::pop_root(&mut ctx, structure_root));
    (result, text)
}

#[test]
fn a_print_object_function_replaces_the_structure_printer() {
    assert_eq!(
        print_structure_with(printing_method),
        (Ok(()), "m".to_owned())
    );
}

#[test]
fn an_undefined_print_object_function_falls_back_to_the_printer() {
    let (result, text) = print_structure_with(method_without_applicable_primary);
    assert_eq!(result, Ok(()));
    assert!(text.starts_with('#'), "{text}");
}

#[test]
fn a_print_object_failure_reaches_the_caller() {
    assert_eq!(
        print_structure_with(failing_method),
        (Err(ObjectError::TypeError), String::new())
    );
}

#[test]
fn a_true_stream_designator_writes_to_terminal_io() {
    let (runtime, mut ctx) = printer_runtime();
    let constructor = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let mut stream = runtime.call_builtin(&mut ctx, constructor, &[]).unwrap();
    let stream_root = ncl_object::push_root(&mut ctx, &mut stream);
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP").unwrap();
    let (terminal, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "*TERMINAL-IO*")
        .unwrap();
    ncl_object::set_symbol_value(&mut ctx, terminal, stream).unwrap();
    let prin1 = function(&runtime, &mut ctx, "PRIN1");
    runtime
        .call_builtin(&mut ctx, prin1, &[Word::fixnum(5), Word::TRUE])
        .unwrap();
    assert_eq!(output(&runtime, &mut ctx, stream), "5");
    assert!(ncl_object::pop_root(&mut ctx, stream_root));
}

#[test]
fn readably_printing_a_function_fails() {
    let (runtime, mut ctx) = printer_runtime();
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP").unwrap();
    let (readably, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "*PRINT-READABLY*")
        .unwrap();
    ncl_object::set_symbol_value(&mut ctx, readably, Word::TRUE).unwrap();
    let prin1 = function(&runtime, &mut ctx, "PRIN1");
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    let object = runtime.function(&mut ctx, "COMMON-LISP", "PRIN1").unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, prin1, &[object]),
        Err(ObjectError::Layout)
    );
    let condition = ctx.take_pending_condition().unwrap();
    let class = ncl_conditions::condition_class_of(&ctx, condition).unwrap();
    assert_eq!(
        Some(class),
        ncl_conditions::condition_class(&mut ctx, &runtime, "PRINT-NOT-READABLE")
    );
}

#[test]
fn a_runtime_without_conditions_fails_without_a_pending_condition() {
    let (runtime, mut ctx) = printer_runtime();
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP").unwrap();
    let (readably, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "*PRINT-READABLY*")
        .unwrap();
    ncl_object::set_symbol_value(&mut ctx, readably, Word::TRUE).unwrap();
    let prin1 = function(&runtime, &mut ctx, "PRIN1");
    let object = runtime.function(&mut ctx, "COMMON-LISP", "PRIN1").unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, prin1, &[object]),
        Err(ObjectError::Layout)
    );
    assert_eq!(ctx.take_pending_condition(), None);
}
