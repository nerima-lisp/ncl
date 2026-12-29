#![expect(clippy::unwrap_used, reason = "Tests assert on printer failures.")]

//! A failed write stops the printer and reaches the caller, wherever it is.

use std::cell::{Cell, RefCell};

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    Arity, ArrayElementType, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList,
    MultipleValues, ObjectError, Package, Parameter, ParameterType, Runtime, RustBuiltin,
    ThreadContext, Word, make_cons, make_instance, make_simple_vector, make_string, make_structure,
    set_symbol_value,
};
use ncl_printer::{CharSink, PrintError, PrintOptions, write};

const TWO_ARGUMENTS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("OBJECT"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
];
const ONE_ARGUMENT: &[Parameter] = &[Parameter {
    name: BuiltinName::new("STREAM"),
    ty: ParameterType::Any,
}];

thread_local! {
    /// The stream writes that succeed before every later one fails.
    static REMAINING: Cell<usize> = const { Cell::new(usize::MAX) };
    static WRITERS: RefCell<Vec<HeapRootedWord>> = const { RefCell::new(Vec::new()) };
}

struct LimitedSink {
    remaining: usize,
    written: String,
}

impl CharSink for LimitedSink {
    fn write_char(&mut self, character: char) -> Result<(), PrintError> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| PrintError::Sink("full".to_owned()))?;
        self.written.push(character);
        Ok(())
    }
}

fn limited_write(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    writer: usize,
) -> Result<Word, ObjectError> {
    let remaining = REMAINING.get().checked_sub(1);
    REMAINING.set(remaining.ok_or(ObjectError::ControlError)?);
    let writer = WRITERS.with(|writers| writers.borrow().get(writer).map(HeapRootedWord::get));
    let writer = FunctionObject::try_from(writer.ok_or(ObjectError::Layout)?)?;
    runtime.call_builtin(ctx, writer, &[args.required(0)?, args.required(1)?])
}

fn limited_write_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    limited_write(ctx, runtime, args, 0)
}

fn limited_write_char(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    limited_write(ctx, runtime, args, 1)
}

/// Print the elements of the enclosing block's list as lists of their own.
fn nested_blocks(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = HeapRootedWord::new(ctx, args.required(0)?)?;
    for _ in 0..2 {
        let element = call(runtime, ctx, ("NCL-EXT", "%PPRINT-POP"), &[])?;
        let arguments = [stream.get(), element];
        call(runtime, ctx, ("COMMON-LISP", "PPRINT-FILL"), &arguments)?;
    }
    Ok(Word::NIL)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name): (&str, &str),
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, package, name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, arguments)
}

fn define(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name): (BuiltinPackage, &'static str),
    parameters: &'static [Parameter],
    function: RustBuiltin,
) {
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(parameters),
        convention: BuiltinConvention::Direct(Arity::exact(parameters.len().try_into().unwrap())),
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(package, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, function),
        )
        .unwrap();
}

/// A runtime whose stream writes fail once `REMAINING` is used up.
fn runtime_with_limited_writes() -> (Runtime, ThreadContext) {
    let (runtime, mut ctx) = context();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    let writers = ["WRITE-STRING", "WRITE-CHAR"].map(|name| {
        let writer = runtime.function(&mut ctx, "COMMON-LISP", name).unwrap();
        HeapRootedWord::new(&ctx, writer).unwrap()
    });
    WRITERS.set(writers.into());
    let functions: [(&'static str, RustBuiltin); 2] = [
        ("WRITE-STRING", limited_write_string),
        ("WRITE-CHAR", limited_write_char),
    ];
    for (name, function) in functions {
        let identifier = (BuiltinPackage::CommonLisp, name);
        define(&runtime, &mut ctx, identifier, TWO_ARGUMENTS, function);
    }
    let identifier = (BuiltinPackage::NclTest, "NESTED-BLOCKS");
    define(&runtime, &mut ctx, identifier, ONE_ARGUMENT, nested_blocks);
    (runtime, ctx)
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> HeapRootedWord {
    let package = runtime.find_package(ctx, "COMMON-LISP").unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap();
    HeapRootedWord::new(ctx, symbol).unwrap()
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, items: &[&HeapRootedWord]) -> HeapRootedWord {
    let list = HeapRootedWord::new(ctx, Word::NIL).unwrap();
    for item in items.iter().rev() {
        list.set(make_cons(ctx, runtime, item.get(), list.get()).unwrap());
    }
    list
}

fn characters(ctx: &ThreadContext, string: Word) -> String {
    (0..ncl_object::string_length(ctx, string).unwrap())
        .map(|index| ncl_object::string_ref(ctx, string, index).unwrap())
        .collect()
}

#[test]
fn a_sink_failure_at_every_position_stops_the_printer() {
    let (runtime, mut ctx) = context();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let text = make_string(&mut ctx, &runtime, &['a', '"']).unwrap();
    let text = HeapRootedWord::new(&ctx, text).unwrap();
    let quote = symbol(&runtime, &mut ctx, "QUOTE");
    let quoted = list(&runtime, &mut ctx, &[&quote, &text]);
    let pair = make_cons(&mut ctx, &runtime, one.get(), text.get()).unwrap();
    let pair = HeapRootedWord::new(&ctx, pair).unwrap();
    let vector = make_simple_vector(&mut ctx, &runtime, &[one.get(), pair.get()]).unwrap();
    let vector = HeapRootedWord::new(&ctx, vector).unwrap();
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: one.get(),
        adjustable: false,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], options).unwrap();
    let matrix = HeapRootedWord::new(&ctx, matrix).unwrap();
    let make_stream = ("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM");
    let stream = call(&runtime, &mut ctx, make_stream, &[]).unwrap();
    let stream = HeapRootedWord::new(&ctx, stream).unwrap();
    let object = list(
        &runtime,
        &mut ctx,
        &[&quoted, &pair, &vector, &matrix, &pair, &stream],
    );

    assert_every_character_can_fail(&runtime, &mut ctx, &object);
}

#[test]
fn malformed_operator_name_is_reported_without_printing_an_abbreviation() {
    let (runtime, mut ctx) = context();
    let operator = symbol(&runtime, &mut ctx, "BROKEN-ABBREVIATION-OPERATOR");
    let name = ncl_object::symbol_name(&ctx, operator.get()).unwrap();
    let name = HeapRootedWord::new(&ctx, name).unwrap();
    let value = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let form = list(&runtime, &mut ctx, &[&operator, &value]);
    ctx.write_object_slot(
        operator.get(),
        ncl_object::symbol_offset::NAME,
        Word::fixnum(7),
    )
    .unwrap();
    let mut sink = LimitedSink {
        remaining: usize::MAX,
        written: String::new(),
    };
    let options = PrintOptions::new();
    assert!(write(&mut ctx, &runtime, form.get(), &mut sink, &options).is_err());
    assert!(sink.written.is_empty());
    ctx.write_object_slot(operator.get(), ncl_object::symbol_offset::NAME, name.get())
        .unwrap();
    write(&mut ctx, &runtime, form.get(), &mut sink, &options).unwrap();
    assert!(sink.written.contains("BROKEN-ABBREVIATION-OPERATOR"));
}

#[test]
fn a_sink_failure_stops_the_printing_of_a_structure() {
    let (runtime, mut ctx) = context();
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let name = symbol(&runtime, &mut ctx, "POINT");
    let descriptors = ["X", "Y"].map(|slot| {
        let slot = symbol(&runtime, &mut ctx, slot);
        let descriptor = make_simple_vector(&mut ctx, &runtime, &[slot.get()]).unwrap();
        HeapRootedWord::new(&ctx, descriptor).unwrap()
    });
    let slots = descriptors.each_ref().map(HeapRootedWord::get);
    let slots = make_simple_vector(&mut ctx, &runtime, &slots).unwrap();
    let class = [name.get(), Word::NIL, Word::NIL, Word::NIL, slots];
    let class = make_simple_vector(&mut ctx, &runtime, &class).unwrap();
    let layout = runtime.register_structure_layout(2).unwrap();
    runtime
        .register_structure_class_with_parent(&mut ctx, layout, None, name.get(), class)
        .unwrap();
    let point = make_structure(&mut ctx, &runtime, layout, &[one.get(), one.get()]).unwrap();
    let point = HeapRootedWord::new(&ctx, point).unwrap();
    assert_every_character_can_fail(&runtime, &mut ctx, &point);
}

/// Prints `object` whole, and then into sinks that fail at each character.
fn assert_every_character_can_fail(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: &HeapRootedWord,
) {
    let options = PrintOptions::new().with_circle(true);
    for options in [
        options,
        options.with_length(Some(1)),
        options.with_level(Some(1)),
    ] {
        let mut whole = LimitedSink {
            remaining: usize::MAX,
            written: String::new(),
        };
        write(ctx, runtime, object.get(), &mut whole, &options).unwrap();
        for remaining in 0..whole.written.chars().count() {
            let mut sink = LimitedSink {
                remaining,
                written: String::new(),
            };
            assert_eq!(
                write(ctx, runtime, object.get(), &mut sink, &options),
                Err(PrintError::Sink("full".to_owned()))
            );
            assert!(whole.written.starts_with(&sink.written));
            assert_eq!(sink.written.chars().count(), remaining);
        }
    }
}

#[test]
fn a_stream_failure_at_every_write_reaches_the_caller() {
    let (runtime, mut ctx) = runtime_with_limited_writes();
    let make_stream = ("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM");
    let stream = call(&runtime, &mut ctx, make_stream, &[]).unwrap();
    let stream = HeapRootedWord::new(&ctx, stream).unwrap();
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let nil = HeapRootedWord::new(&ctx, Word::NIL).unwrap();
    let empty = make_string(&mut ctx, &runtime, &[]).unwrap();
    let empty = HeapRootedWord::new(&ctx, empty).unwrap();
    let part = list(&runtime, &mut ctx, &[&one]);
    let shared = list(&runtime, &mut ctx, &[&part, &part]);
    let dotted = make_cons(&mut ctx, &runtime, part.get(), one.get()).unwrap();
    let dotted = HeapRootedWord::new(&ctx, dotted).unwrap();
    let tail = make_cons(&mut ctx, &runtime, part.get(), part.get()).unwrap();
    let tail = HeapRootedWord::new(&ctx, tail).unwrap();
    let cycle = list(&runtime, &mut ctx, &[&one]);
    ncl_object::rplacd(&mut ctx, cycle.get(), cycle.get()).unwrap();
    let body = runtime.function(&mut ctx, "NCL-TEST", "NESTED-BLOCKS");
    let body = HeapRootedWord::new(&ctx, body.unwrap()).unwrap();
    for (name, value) in [
        ("*PRINT-PRETTY*", Word::TRUE),
        ("*PRINT-CIRCLE*", Word::TRUE),
    ] {
        let variable = symbol(&runtime, &mut ctx, name);
        set_symbol_value(&mut ctx, variable.get(), value).unwrap();
    }
    let length = symbol(&runtime, &mut ctx, "*PRINT-LENGTH*");
    let level = symbol(&runtime, &mut ctx, "*PRINT-LEVEL*");

    let block = ("NCL-EXT", "%PPRINT-LOGICAL-BLOCK");
    let nested = [&stream, &shared, &empty, &nil, &empty, &body];
    let mut cases = vec![(block, nested.to_vec(), "#1=(1)#1#")];
    for (name, object, expected) in [
        ("PRINT", &shared, "\n(#1=(1) #1#) "),
        ("PPRINT", &shared, "\n(#1=(1) #1#)"),
        ("PRIN1", &shared, "(#1=(1) #1#)"),
        ("PRINC", &shared, "(#1=(1) #1#)"),
    ] {
        cases.push((("COMMON-LISP", name), vec![object, &stream], expected));
    }
    for (name, object, expected) in [
        ("PPRINT-FILL", &dotted, "((1) . 1)"),
        ("PPRINT-LINEAR", &tail, "(#1=(1) . #1#)"),
        ("PPRINT-TABULAR", &shared, "(#1=(1)          #1#)"),
        ("PPRINT-FILL", &cycle, "#1=(1 . #1#)"),
        ("PPRINT-FILL", &one, "1"),
    ] {
        cases.push((("COMMON-LISP", name), vec![&stream, object], expected));
    }
    for (function, arguments, expected) in &cases {
        assert_every_write_can_fail(&runtime, &mut ctx, *function, arguments, expected);
    }
    set_symbol_value(&mut ctx, length.get(), one.get()).unwrap();
    let fill = ("COMMON-LISP", "PPRINT-FILL");
    assert_every_write_can_fail(&runtime, &mut ctx, fill, &[&stream, &dotted], "((1) . 1)");
    assert_every_write_can_fail(&runtime, &mut ctx, fill, &[&stream, &shared], "((1) ...)");
    set_symbol_value(&mut ctx, level.get(), Word::fixnum(0)).unwrap();
    assert_every_write_can_fail(&runtime, &mut ctx, fill, &[&stream, &shared], "#");
}

/// Call `function`, whose second or first argument is a string output stream,
/// and check its output. Then fail each of its writes in turn.
fn assert_every_write_can_fail(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    function: (&str, &str),
    arguments: &[&HeapRootedWord],
    expected: &str,
) {
    let run = |ctx: &mut ThreadContext, remaining| {
        let words: Vec<Word> = arguments.iter().map(|argument| argument.get()).collect();
        REMAINING.set(remaining);
        let result = call(runtime, ctx, function, &words).map(drop);
        let left = REMAINING.replace(usize::MAX);
        let stream = arguments
            .iter()
            .map(|argument| argument.get())
            .find(|word| is_stream(ctx, *word))
            .unwrap();
        let contents = ("COMMON-LISP", "GET-OUTPUT-STREAM-STRING");
        let string = call(runtime, ctx, contents, &[stream]).unwrap();
        (result, left, characters(ctx, string))
    };
    let (result, left, text) = run(ctx, usize::MAX);
    assert_eq!(result, Ok(()), "{function:?}");
    assert_eq!(text, expected, "{function:?}");
    for remaining in 0..usize::MAX - left {
        let (result, _, text) = run(ctx, remaining);
        assert_eq!(
            result,
            Err(ObjectError::ControlError),
            "{function:?} {remaining}"
        );
        assert!(expected.starts_with(&text), "{function:?} {remaining}");
    }
}

fn is_stream(ctx: &ThreadContext, word: Word) -> bool {
    matches!(
        ncl_object::classify_object(ctx, word),
        ncl_object::ObjectRef::Stream(_)
    )
}

#[test]
fn a_restart_without_its_slots_cannot_be_reported() {
    let (runtime, mut ctx) = context();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    let class = runtime.class(&mut ctx, "RESTART").unwrap();
    let restart = make_instance(&mut ctx, &runtime, class, &[]).unwrap();
    let restart = HeapRootedWord::new(&ctx, restart.as_word()).unwrap();
    let restarts = list(&runtime, &mut ctx, &[&restart]);
    let options = PrintOptions::new().with_escape(false);
    for object in [restart, restarts] {
        let mut sink = LimitedSink {
            remaining: usize::MAX,
            written: String::new(),
        };
        let result = write(&mut ctx, &runtime, object.get(), &mut sink, &options);
        assert!(result.is_err(), "{result:?}");
    }
}
