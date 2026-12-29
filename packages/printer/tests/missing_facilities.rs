#![expect(clippy::unwrap_used, reason = "Tests assert on printer failures.")]

//! The printer without streams or type predicates, and with broken dispatch
//! tables and print functions.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues,
    ObjectError, Package, Parameter, ParameterType, Runtime, ThreadContext, Word, car, cdr,
    make_cons, make_simple_vector, make_structure, set_symbol_plist, set_symbol_value,
};
use ncl_printer::{pprint_dispatch, set_pprint_dispatch};

const PRINT_FUNCTION_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("OBJECT"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("DEPTH"),
        ty: ParameterType::Any,
    },
];

fn printer_only() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, arguments)
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, package: &str, name: &str) -> HeapRootedWord {
    let package = runtime.find_package(ctx, package).unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap();
    HeapRootedWord::new(ctx, symbol).unwrap()
}

const fn failing_print_function(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::ControlError)
}

#[test] // CLHS 8.1 DEFSTRUCT: PRIN1 calls the :PRINT-FUNCTION of the structure.
fn a_failing_structure_print_function_reaches_the_caller() {
    let (runtime, mut ctx) = printer_only();
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(PRINT_FUNCTION_PARAMETERS),
        convention: BuiltinConvention::Direct(Arity::exact(3)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("FAILING-PRINT")),
            BuiltinImplementation::direct(descriptor, failing_print_function),
        )
        .unwrap();
    let function = HeapRootedWord::new(&ctx, function.as_word()).unwrap();
    let name = symbol(&runtime, &mut ctx, "COMMON-LISP-USER", "PRINTED");
    runtime.ensure_package(&mut ctx, "NCL").unwrap();
    let key = symbol(&runtime, &mut ctx, "NCL", "%STRUCTURE-PRINT-FUNCTION");
    let class = make_simple_vector(&mut ctx, &runtime, &[name.get()]).unwrap();
    let layout = runtime.register_structure_layout(0).unwrap();
    runtime
        .register_structure_class_with_parent(&mut ctx, layout, None, name.get(), class)
        .unwrap();
    let property = make_cons(&mut ctx, &runtime, function.get(), Word::NIL).unwrap();
    let property = make_cons(&mut ctx, &runtime, key.get(), property).unwrap();
    set_symbol_plist(&mut ctx, name.get(), property).unwrap();
    let structure = make_structure(&mut ctx, &runtime, layout, &[]).unwrap();
    assert_eq!(
        call(&runtime, &mut ctx, "PRIN1", &[structure]),
        Err(ObjectError::ControlError)
    );
}

#[test] // CLHS 22.2.1.4: the pretty printer calls the function that the table selects.
fn pretty_printing_reports_a_broken_dispatch_entry() {
    let (runtime, mut ctx) = printer_only();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    let stream = call(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM", &[]).unwrap();
    let stream = HeapRootedWord::new(&ctx, stream).unwrap();
    let object = Word::fixnum(1);
    let not_a_function = Word::fixnum(7);
    let table = set_pprint_dispatch(&mut ctx, &runtime, object, not_a_function, Word::NIL).unwrap();
    let table = HeapRootedWord::new(&ctx, table).unwrap();
    let entry = car(&ctx, table.get()).unwrap();
    let broken = make_cons(&mut ctx, &runtime, Word::fixnum(5), Word::NIL).unwrap();
    let broken = make_cons(&mut ctx, &runtime, entry, broken).unwrap();
    let broken = HeapRootedWord::new(&ctx, broken).unwrap();
    let pretty = symbol(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-PRETTY*");
    set_symbol_value(&mut ctx, pretty.get(), Word::TRUE).unwrap();
    let variable = symbol(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-PPRINT-DISPATCH*");
    for (table, object, expected) in [
        (&table, object, Err(ObjectError::TypeError)),
        (&table, Word::fixnum(2), Ok(Word::fixnum(2))),
        (&broken, Word::fixnum(2), Err(ObjectError::TypeError)),
    ] {
        set_symbol_value(&mut ctx, variable.get(), table.get()).unwrap();
        assert_eq!(
            call(&runtime, &mut ctx, "PRIN1", &[object, stream.get()]),
            expected
        );
    }
}

#[test] // CLHS 22.4 PPRINT-DISPATCH: the table must be a pprint dispatch table.
fn a_broken_dispatch_table_is_an_error() {
    let (runtime, mut ctx) = printer_only();
    let object = Word::fixnum(1);
    let not_entries = make_cons(&mut ctx, &runtime, object, Word::NIL).unwrap();
    let not_entries = HeapRootedWord::new(&ctx, not_entries).unwrap();
    for table in [object, not_entries.get()] {
        assert_eq!(
            pprint_dispatch(&mut ctx, &runtime, object, table),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            set_pprint_dispatch(&mut ctx, &runtime, object, Word::TRUE, table),
            Err(ObjectError::TypeError)
        );
        for (name, arguments) in [
            ("COPY-PPRINT-DISPATCH", vec![table]),
            ("PPRINT-DISPATCH", vec![object, table]),
        ] {
            assert_eq!(
                call(&runtime, &mut ctx, name, &arguments),
                Err(ObjectError::TypeError),
                "{name}"
            );
        }
    }
}

#[test]
fn a_type_specifier_does_not_match_without_typep_and_equal() {
    let (runtime, mut ctx) = printer_only();
    let integer = symbol(&runtime, &mut ctx, "COMMON-LISP", "INTEGER");
    let string = symbol(&runtime, &mut ctx, "COMMON-LISP", "STRING");
    let float = symbol(&runtime, &mut ctx, "COMMON-LISP", "FLOAT");
    let table = HeapRootedWord::new(&ctx, Word::NIL).unwrap();
    for specifier in [&integer, &string, &float] {
        let function = Word::fixnum(7);
        let updated =
            set_pprint_dispatch(&mut ctx, &runtime, specifier.get(), function, table.get());
        table.set(updated.unwrap());
    }
    let mut specifiers = Vec::new();
    let mut rest = table.get();
    while rest != Word::NIL {
        specifiers.push(car(&ctx, car(&ctx, rest).unwrap()).unwrap());
        rest = cdr(&ctx, rest).unwrap();
    }
    assert_eq!(specifiers, [float.get(), string.get(), integer.get()]);
    assert_eq!(
        pprint_dispatch(&mut ctx, &runtime, Word::fixnum(1), table.get()),
        Ok(Word::NIL)
    );
}
