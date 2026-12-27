//! Format functions supplied as format controls, and the error paths of the
//! builtins that accept them.

#![expect(
    clippy::expect_used,
    reason = "tests assert on registered builtin results from valid fixtures"
)]

use ncl_lib_format::register;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues, ObjectError,
    Package, Parameter, ParameterType, Runtime, ThreadContext, Word, make_cons, make_string,
    set_symbol_value, string_ref, symbol_value,
};

const STREAM: Parameter = Parameter {
    name: BuiltinName::new("STREAM"),
    ty: ParameterType::Any,
};
const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Lisp {
    fn new() -> Self {
        let runtime = Runtime::new().expect("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("context");
        ncl_conditions::register(&runtime, &mut ctx).expect("conditions");
        ncl_lib_streams::register(&runtime, &mut ctx).expect("streams");
        register(&runtime, &mut ctx).expect("format");
        runtime
            .register_builtin(
                &mut ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("TAKE-ONE")),
                BuiltinImplementation::adapted(
                    Builtin {
                        lambda_list: LambdaList::with_rest(&[STREAM], ARGUMENT),
                        convention: BuiltinConvention::Adapted,
                    },
                    take_one,
                    pass_arguments,
                ),
            )
            .expect("register TAKE-ONE");
        Self { runtime, ctx }
    }

    fn function(&mut self, package: &str, name: &str) -> Word {
        self.runtime
            .function(&mut self.ctx, package, name)
            .expect(name)
    }

    fn call(&mut self, package: &str, name: &str, args: &[Word]) -> Result<Word, ObjectError> {
        let function = FunctionObject::try_from(self.function(package, name)).expect(name);
        self.runtime.call_builtin(&mut self.ctx, function, args)
    }

    fn string(&mut self, text: &str) -> HeapRootedWord {
        let characters = text.chars().collect::<Vec<_>>();
        let word = make_string(&mut self.ctx, &self.runtime, &characters).expect("string");
        HeapRootedWord::new(&self.ctx, word).expect("root string")
    }

    fn list(&mut self, values: &[Word]) -> HeapRootedWord {
        let list = HeapRootedWord::new(&self.ctx, Word::NIL).expect("root list");
        for value in values.iter().rev() {
            list.set(make_cons(&mut self.ctx, &self.runtime, *value, list.get()).expect("cons"));
        }
        list
    }

    fn read(&self, value: Word) -> String {
        let length = ncl_object::string_length(&self.ctx, value).expect("length");
        (0..length)
            .map(|index| string_ref(&self.ctx, value, index).expect("character"))
            .collect()
    }

    /// `(format nil control function . arguments)`
    fn format_with_take_one(
        &mut self,
        control: &str,
        arguments: &[Word],
    ) -> Result<String, ObjectError> {
        let control = self.string(control);
        let function = self.function("NCL-TEST", "TAKE-ONE");
        let mut words = vec![Word::NIL, control.get(), function];
        words.extend_from_slice(arguments);
        let result = self.call("COMMON-LISP", "FORMAT", &words)?;
        Ok(self.read(result))
    }

    fn string_stream(&mut self) -> HeapRootedWord {
        let stream = self
            .call("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM", &[])
            .expect("stream");
        HeapRootedWord::new(&self.ctx, stream).expect("root stream")
    }

    fn stream_text(&mut self, stream: &HeapRootedWord) -> String {
        let text = self
            .call("COMMON-LISP", "GET-OUTPUT-STREAM-STRING", &[stream.get()])
            .expect("output");
        self.read(text)
    }
}

fn pass_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect()
}

/// A format function that writes its first argument as `<x>` and returns the rest.
fn take_one(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let words = pass_arguments(args)?;
    ncl_object::with_rooted_slice(ctx, &words, |ctx, words| {
        let characters = "<~A>".chars().collect::<Vec<_>>();
        let control = make_string(ctx, runtime, &characters)?;
        let format = runtime
            .function(ctx, "COMMON-LISP", "FORMAT")
            .ok_or(ObjectError::UndefinedFunction)
            .and_then(FunctionObject::try_from)?;
        let [stream, first, ..] = *words else {
            return Err(ObjectError::TypeError);
        };
        runtime.call_builtin(ctx, format, &[stream, control, first])?;
        let mut tail = Word::NIL;
        for index in (2..words.len()).rev() {
            let value = *words.get(index).ok_or(ObjectError::Layout)?;
            tail = ncl_object::with_root(ctx, &mut tail, |ctx, tail| {
                make_cons(ctx, runtime, value, *tail)
            })?;
        }
        Ok(tail)
    })
}

const fn numbers() -> [Word; 3] {
    [Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)]
}

#[test] // CLHS 22.3.7.4: the control of an empty iteration may be a function
fn empty_iteration_bodies_apply_a_function_control() {
    let mut lisp = Lisp::new();

    let numbered = lisp.list(&numbers());
    assert_eq!(
        lisp.format_with_take_one("~{~}", &[numbered.get()]),
        Ok("<1><2><3>".to_owned())
    );
    let numbered = lisp.list(&numbers());
    assert_eq!(
        lisp.format_with_take_one("~2{~}", &[numbered.get()]),
        Ok("<1><2>".to_owned())
    );
    assert_eq!(
        lisp.format_with_take_one("~@{~}", &numbers()),
        Ok("<1><2><3>".to_owned())
    );
    let first = lisp.list(&[Word::fixnum(1)]);
    let second = lisp.list(&[Word::fixnum(2)]);
    let outer = lisp.list(&[first.get(), second.get()]);
    assert_eq!(
        lisp.format_with_take_one("~:{~}", &[outer.get()]),
        Ok("<1><2>".to_owned())
    );
    assert_eq!(
        lisp.format_with_take_one("~:@{~}", &[first.get(), second.get()]),
        Ok("<1><2>".to_owned())
    );
}

#[test] // CLHS 22.3.7.6: ~? and ~@? accept a format function
fn recursive_directives_apply_a_function_control() {
    let mut lisp = Lisp::new();

    assert_eq!(
        lisp.format_with_take_one("~@?|~A", &[Word::fixnum(1), Word::fixnum(2)]),
        Ok("<1>|2".to_owned())
    );
    let numbered = lisp.list(&numbers());
    assert_eq!(
        lisp.format_with_take_one("~?|", &[numbered.get()]),
        Ok("<1>|".to_owned())
    );
}

#[test]
fn function_controls_reject_unusable_arguments() {
    let mut lisp = Lisp::new();
    let control = lisp.string("~{~}");

    assert_eq!(
        lisp.call(
            "COMMON-LISP",
            "FORMAT",
            &[Word::NIL, control.get(), Word::fixnum(1), Word::NIL],
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        lisp.format_with_take_one("~@?", &[]),
        Err(ObjectError::TypeError)
    );
    let single = lisp.list(&[Word::fixnum(1)]);
    assert_eq!(
        lisp.format_with_take_one("~?", &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        lisp.format_with_take_one("~{~}", &[single.get()]),
        Ok("<1>".to_owned())
    );
}

#[test] // CLHS FORMAT: destinations of a function control
fn format_sends_a_function_control_to_its_destination() {
    let mut lisp = Lisp::new();
    let stream = lisp.string_stream();
    let take_one = lisp.function("NCL-TEST", "TAKE-ONE");
    assert_eq!(
        lisp.call(
            "COMMON-LISP",
            "FORMAT",
            &[stream.get(), take_one, Word::fixnum(4)],
        ),
        Ok(Word::NIL)
    );
    assert_eq!(lisp.stream_text(&stream), "<4>");

    let package = lisp
        .runtime
        .find_package(&lisp.ctx, "COMMON-LISP")
        .expect("COMMON-LISP package");
    let (output, _) = Package::from_word(package)
        .intern(&mut lisp.ctx, &lisp.runtime, "*STANDARD-OUTPUT*")
        .expect("standard output symbol");
    let previous = symbol_value(&lisp.ctx, output).expect("standard output");
    let previous = HeapRootedWord::new(&lisp.ctx, previous).expect("root previous");
    let stream = lisp.string_stream();
    set_symbol_value(&mut lisp.ctx, output, stream.get()).expect("rebind");
    let take_one = lisp.function("NCL-TEST", "TAKE-ONE");
    let result = lisp.call(
        "COMMON-LISP",
        "FORMAT",
        &[Word::TRUE, take_one, Word::fixnum(5)],
    );
    set_symbol_value(&mut lisp.ctx, output, previous.get()).expect("restore");
    assert_eq!(result, Ok(Word::NIL));
    assert_eq!(lisp.stream_text(&stream), "<5>");

    let take_one = lisp.function("NCL-TEST", "TAKE-ONE");
    for destination in [Word::NIL, Word::TRUE] {
        assert_eq!(
            lisp.call("COMMON-LISP", "FORMAT", &[destination, take_one]),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(
        lisp.call("COMMON-LISP", "FORMAT", &[Word::fixnum(1), take_one]),
        Err(ObjectError::TypeError)
    );
}

#[test] // CLHS FORMATTER: failures of the generated function
fn formatter_runtime_signals_its_errors() {
    let mut lisp = Lisp::new();
    let stream = lisp.string_stream();
    let empty = lisp.list(&[]);

    for text in ["~A", "~"] {
        let control = lisp.string(text);
        assert_eq!(
            lisp.call(
                "NCL-EXT",
                "%FORMATTER",
                &[stream.get(), control.get(), empty.get()],
            ),
            Err(ObjectError::TypeError),
            "{text}"
        );
        assert!(lisp.ctx.take_pending_condition().is_some(), "{text}");
    }

    let control = lisp.string("x");
    assert_eq!(
        lisp.call(
            "NCL-EXT",
            "%FORMATTER",
            &[Word::fixnum(1), control.get(), empty.get()],
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        lisp.call(
            "NCL-EXT",
            "%FORMATTER",
            &[stream.get(), Word::fixnum(1), empty.get()],
        ),
        Err(ObjectError::TypeError)
    );
    let improper =
        make_cons(&mut lisp.ctx, &lisp.runtime, Word::NIL, Word::fixnum(1)).expect("improper list");
    let improper = HeapRootedWord::new(&lisp.ctx, improper).expect("root improper list");
    assert!(
        lisp.call(
            "NCL-EXT",
            "%FORMATTER",
            &[stream.get(), control.get(), improper.get()],
        )
        .is_err()
    );

    lisp.call("COMMON-LISP", "CLOSE", &[stream.get()])
        .expect("close");
    assert_eq!(
        lisp.call(
            "NCL-EXT",
            "%FORMATTER",
            &[stream.get(), control.get(), empty.get()],
        ),
        Err(ObjectError::TypeError)
    );
}
