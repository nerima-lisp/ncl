//! `READ`, `READ-DELIMITED-LIST`, and the macro character builtins, under GC
//! stress so that every word held across a stream read must be rooted.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Tests assert on builtin results."
)]

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    FunctionDesignator, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Package,
    Parameter, ParameterType, Runtime, Symbol, ThreadContext, Word, car, cdr, make_string,
    set_symbol_value, string_length, string_ref, symbol_value,
};
use ncl_reader::{
    get_dispatch_macro_character, get_macro_character, make_dispatch_macro_character,
    set_dispatch_macro_character, set_macro_character, set_syntax_from_char,
};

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
const NUMBER: Parameter = Parameter {
    name: BuiltinName::new("NUMBER"),
    ty: ParameterType::Any,
};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Lisp {
    fn new() -> Self {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_reader::register(&runtime, &mut ctx).unwrap();
        ncl_lib_streams::register_with_context(&runtime, &mut ctx).unwrap();
        let user = runtime
            .ensure_package(&mut ctx, "COMMON-LISP-USER")
            .unwrap();
        let user = HeapRootedWord::new(&ctx, user).unwrap();
        let common_lisp = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        let (variable, _) = Package::from_word(common_lisp)
            .intern(&mut ctx, &runtime, "*PACKAGE*")
            .unwrap();
        set_symbol_value(&mut ctx, variable, user.get()).unwrap();
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        Self { runtime, ctx }
    }

    fn root(&self, word: Word) -> HeapRootedWord {
        HeapRootedWord::new(&self.ctx, word).unwrap()
    }

    fn symbol(&mut self, package: &str, name: &str) -> Word {
        let package = self.runtime.find_package(&self.ctx, package).unwrap();
        Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .unwrap()
            .0
    }

    fn call(
        &mut self,
        name: &str,
        arguments: &[&HeapRootedWord],
    ) -> Result<Vec<Word>, ObjectError> {
        let symbol = self.symbol("COMMON-LISP", name);
        let arguments = arguments.iter().map(|word| word.get()).collect::<Vec<_>>();
        let mut values = MultipleValues::default();
        let value = BuiltinFunctionCaller.call_function(
            &mut self.ctx,
            &self.runtime,
            FunctionDesignator::Symbol(Symbol::from_word(symbol)),
            FunctionArguments::new(&arguments),
            &mut values,
        )?;
        Ok(if values.is_explicit() {
            values.as_slice().to_vec()
        } else {
            vec![value]
        })
    }

    fn first(&mut self, name: &str, arguments: &[&HeapRootedWord]) -> HeapRootedWord {
        let values = self
            .call(name, arguments)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        self.root(values.first().copied().unwrap_or(Word::NIL))
    }

    fn string(&mut self, text: &str) -> HeapRootedWord {
        let chars = text.chars().collect::<Vec<_>>();
        let string = make_string(&mut self.ctx, &self.runtime, &chars).unwrap();
        self.root(string)
    }

    fn stream(&mut self, text: &str) -> HeapRootedWord {
        let string = self.string(text);
        self.first("MAKE-STRING-INPUT-STREAM", &[&string])
    }

    fn character(&self, ch: char) -> HeapRootedWord {
        self.root(Word::character(u32::from(ch)))
    }

    fn integers(&self, list: Word) -> Vec<i64> {
        let mut list = list;
        let mut numbers = Vec::new();
        while list != Word::NIL {
            numbers.push(car(&self.ctx, list).unwrap().as_fixnum().unwrap());
            list = cdr(&self.ctx, list).unwrap();
        }
        numbers
    }

    fn text(&self, string: Word) -> String {
        (0..string_length(&self.ctx, string).unwrap())
            .map(|index| string_ref(&self.ctx, string, index).unwrap())
            .collect()
    }

    fn install(
        &mut self,
        name: &'static str,
        lambda_list: LambdaList,
        function: ncl_object::RustBuiltin,
    ) -> HeapRootedWord {
        self.runtime
            .register_builtin(
                &mut self.ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new(name)),
                BuiltinImplementation::adapted(
                    Builtin {
                        lambda_list,
                        convention: BuiltinConvention::Adapted,
                    },
                    function,
                    |args| Ok(args.as_slice().to_vec()),
                )
                .with_nested_evaluation(),
            )
            .unwrap();
        let symbol = self.symbol("NCL-EXT", name);
        self.root(symbol)
    }
}

/// A macro function returning the form that follows the macro character.
fn next_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = args.get(0).ok_or(ObjectError::Layout)?;
    let common_lisp = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let (read, _) = Package::from_word(common_lisp).intern(ctx, runtime, "READ")?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let arguments = [stream.get()];
    let mut values = MultipleValues::default();
    BuiltinFunctionCaller.call_function(
        ctx,
        runtime,
        FunctionDesignator::Symbol(Symbol::from_word(read)),
        FunctionArguments::new(&arguments),
        &mut values,
    )
}

/// A macro function producing nothing, like a comment.
#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin requires a Result-returning callback."
)]
fn nothing(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    values.set(&[]);
    Ok(Word::NIL)
}

/// A dispatch function returning its numeric argument.
fn argument_number(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.get(2).ok_or(ObjectError::Layout)
}

#[test]
fn read_consumes_a_stream_form_by_form() {
    let mut lisp = Lisp::new();
    let stream = lisp.stream("(1 2) ; note\n 34 \"s\"");
    let nil = lisp.root(Word::NIL);
    let end = lisp.root(Word::fixnum(-1));
    let items = lisp.first("READ", &[&stream]);
    assert_eq!(lisp.integers(items.get()), [1, 2]);
    assert_eq!(lisp.first("READ", &[&stream]).get(), Word::fixnum(34));
    let string = lisp.first("READ", &[&stream]);
    assert_eq!(lisp.text(string.get()), "s");
    assert_eq!(lisp.first("READ", &[&stream, &nil, &end]).get(), end.get());
    assert!(lisp.call("READ", &[&stream]).is_err());
}

#[test]
fn read_preserving_whitespace_keeps_the_delimiter() {
    let mut lisp = Lisp::new();
    let kept = lisp.stream("12 x");
    let consumed = lisp.stream("12 x");
    assert_eq!(
        lisp.first("READ-PRESERVING-WHITESPACE", &[&kept]).get(),
        Word::fixnum(12)
    );
    assert_eq!(lisp.first("READ", &[&consumed]).get(), Word::fixnum(12));
    assert_eq!(
        lisp.first("READ-CHAR", &[&kept]).get(),
        lisp.character(' ').get()
    );
    assert_eq!(
        lisp.first("READ-CHAR", &[&consumed]).get(),
        lisp.character('x').get()
    );
}

#[test]
fn read_consumes_the_invalid_character_it_reports() {
    let mut lisp = Lisp::new();
    for text in ["\u{7f}x", "a\u{8}x"] {
        let stream = lisp.stream(text);
        assert!(lisp.call("READ", &[&stream]).is_err());
        lisp.ctx.take_pending_lisp_error();
        assert_eq!(
            lisp.first("READ-CHAR", &[&stream]).get(),
            lisp.character('x').get(),
            "{text:?}"
        );
    }
}

#[test]
fn read_uses_standard_input_for_a_nil_designator() {
    let mut lisp = Lisp::new();
    let stream = lisp.stream("7");
    let variable = lisp.symbol("COMMON-LISP", "*STANDARD-INPUT*");
    set_symbol_value(&mut lisp.ctx, variable, stream.get()).unwrap();
    assert_eq!(lisp.first("READ", &[]).get(), Word::fixnum(7));
}

#[test]
fn read_delimited_list_stops_at_its_character() {
    let mut lisp = Lisp::new();
    let stream = lisp.stream("1 2 #|c|# ]3");
    let closer = lisp.character(']');
    let items = lisp.first("READ-DELIMITED-LIST", &[&closer, &stream]);
    assert_eq!(lisp.integers(items.get()), [1, 2]);
    assert_eq!(lisp.first("READ", &[&stream]).get(), Word::fixnum(3));
}

#[test]
fn a_user_macro_function_reads_from_streams_and_strings() {
    let mut lisp = Lisp::new();
    let function = lisp.install("NEXT-FORM", LambdaList::fixed(PARAMETERS), next_form);
    let bang = lisp.character('!');
    lisp.first("SET-MACRO-CHARACTER", &[&bang, &function]);
    let stream = lisp.stream("!5 6");
    assert_eq!(lisp.first("READ", &[&stream]).get(), Word::fixnum(5));
    assert_eq!(lisp.first("READ", &[&stream]).get(), Word::fixnum(6));
    let text = lisp.string("!(8 9) tail");
    let values = lisp.call("READ-FROM-STRING", &[&text]).unwrap();
    assert_eq!(values.get(1), Some(&Word::fixnum(6)));
    let found = lisp.call("GET-MACRO-CHARACTER", &[&bang]).unwrap();
    assert_eq!(found.get(1), Some(&Word::NIL));
}

#[test]
fn a_macro_function_returning_no_values_reads_as_nothing() {
    let mut lisp = Lisp::new();
    let function = lisp.install("NOTHING", LambdaList::fixed(PARAMETERS), nothing);
    let bang = lisp.character('!');
    let truth = lisp.root(Word::TRUE);
    lisp.first("SET-MACRO-CHARACTER", &[&bang, &function, &truth]);
    let text = lisp.string("(1 ! 2)");
    let items = lisp.first("READ-FROM-STRING", &[&text]);
    assert_eq!(lisp.integers(items.get()), [1, 2]);
    let inside = lisp.string("a!b");
    let symbol = lisp.first("READ-FROM-STRING", &[&inside]);
    let name = ncl_object::symbol_name(&lisp.ctx, symbol.get()).unwrap();
    assert_eq!(lisp.text(name), "A!B");
}

#[test]
fn standard_macro_functions_work_on_another_character() {
    let mut lisp = Lisp::new();
    let nil = lisp.root(Word::NIL);
    for (standard, text) in [
        ('(', "!1 2)"),
        ('"', "!ab!"),
        ('\'', "!x"),
        ('`', "!x"),
        (',', "!x"),
        (';', "!gone\n4"),
        ('#', "!x1F"),
    ] {
        let original = lisp.character(standard);
        let found = lisp
            .call("GET-MACRO-CHARACTER", &[&original, &nil])
            .unwrap();
        let non_terminating = if standard == '#' {
            Word::TRUE
        } else {
            Word::NIL
        };
        assert_eq!(found.get(1), Some(&non_terminating), "{standard}");
        let function = lisp.root(found.first().copied().unwrap());
        let bang = lisp.character('!');
        lisp.first("SET-MACRO-CHARACTER", &[&bang, &function]);
        let stream = lisp.stream(text);
        lisp.first("READ", &[&stream]);
    }
    let right = lisp.character(')');
    let function = lisp.first("GET-MACRO-CHARACTER", &[&right]);
    let bang = lisp.character('!');
    lisp.first("SET-MACRO-CHARACTER", &[&bang, &function]);
    let stream = lisp.stream("!");
    assert!(lisp.call("READ", &[&stream]).is_err());
}

#[test]
fn set_syntax_from_char_copies_standard_behaviour() {
    let mut lisp = Lisp::new();
    let bang = lisp.character('!');
    let semicolon = lisp.character(';');
    lisp.first("SET-SYNTAX-FROM-CHAR", &[&bang, &semicolon]);
    let text = lisp.string("!comment\n3");
    assert_eq!(
        lisp.first("READ-FROM-STRING", &[&text]).get(),
        Word::fixnum(3)
    );
    let quote = lisp.character('"');
    lisp.first("SET-SYNTAX-FROM-CHAR", &[&bang, &quote]);
    let text = lisp.string("!a\"b!");
    let read = lisp.first("READ-FROM-STRING", &[&text]);
    assert_eq!(lisp.text(read.get()), "a\"b");
}

#[test]
fn dispatch_functions_receive_the_numeric_argument() {
    let mut lisp = Lisp::new();
    let lambda_list = LambdaList::with_optional(PARAMETERS, &[NUMBER]);
    let function = lisp.install("ARGUMENT-NUMBER", lambda_list, argument_number);
    let hash = lisp.character('#');
    let bang = lisp.character('!');
    let question = lisp.character('?');
    let digit = lisp.character('1');
    lisp.first("MAKE-DISPATCH-MACRO-CHARACTER", &[&hash]);
    lisp.first("MAKE-DISPATCH-MACRO-CHARACTER", &[&bang]);
    for dispatch in [&hash, &bang] {
        lisp.first(
            "SET-DISPATCH-MACRO-CHARACTER",
            &[dispatch, &question, &function],
        );
        assert_eq!(
            lisp.first("GET-DISPATCH-MACRO-CHARACTER", &[dispatch, &question])
                .get(),
            function.get()
        );
    }
    for (text, expected) in [
        ("#?", Word::NIL),
        ("#3?", Word::fixnum(3)),
        ("!?", Word::NIL),
        ("!12?", Word::fixnum(12)),
    ] {
        let string = lisp.string(text);
        assert_eq!(
            lisp.first("READ-FROM-STRING", &[&string]).get(),
            expected,
            "{text}"
        );
        let stream = lisp.stream(text);
        assert_eq!(lisp.first("READ", &[&stream]).get(), expected, "{text}");
    }
    let dispatcher = lisp.first("GET-MACRO-CHARACTER", &[&bang]);
    let percent = lisp.character('%');
    assert!(
        lisp.call(
            "SET-DISPATCH-MACRO-CHARACTER",
            &[&percent, &question, &function]
        )
        .is_err()
    );
    assert!(dispatcher.get() != Word::NIL);
    assert!(
        lisp.call("SET-DISPATCH-MACRO-CHARACTER", &[&hash, &digit, &function])
            .is_err()
    );
}

#[test]
fn a_copied_readtable_has_its_own_dispatch_tables() {
    let mut lisp = Lisp::new();
    let lambda_list = LambdaList::with_optional(PARAMETERS, &[NUMBER]);
    let function = lisp.install("ARGUMENT-NUMBER", lambda_list, argument_number);
    let bang = lisp.character('!');
    let question = lisp.character('?');
    let nil = lisp.root(Word::NIL);
    lisp.first("MAKE-DISPATCH-MACRO-CHARACTER", &[&bang]);
    let copy = lisp.first("COPY-READTABLE", &[]);
    lisp.first(
        "SET-DISPATCH-MACRO-CHARACTER",
        &[&bang, &question, &function, &copy],
    );
    assert_eq!(
        lisp.first("GET-DISPATCH-MACRO-CHARACTER", &[&bang, &question])
            .get(),
        nil.get()
    );
    assert_eq!(lisp.first("READTABLEP", &[&copy]).get(), Word::TRUE);
    assert_eq!(lisp.first("READTABLEP", &[&nil]).get(), Word::NIL);
    let variable = lisp.symbol("COMMON-LISP", "*READTABLE*");
    let current = symbol_value(&lisp.ctx, variable).unwrap();
    assert_ne!(current, copy.get());
}

#[test]
fn macro_builtins_reject_wrong_argument_types() {
    let number = Word::fixnum(1);
    for (name, count) in [
        ("GET-MACRO-CHARACTER", 1),
        ("SET-MACRO-CHARACTER", 2),
        ("READ-DELIMITED-LIST", 1),
    ] {
        let mut lisp = Lisp::new();
        let number = lisp.root(number);
        let arguments = vec![&number; count];
        assert!(lisp.call(name, &arguments).is_err(), "{name}");
    }
    let mut lisp = Lisp::new();
    let bang = lisp.character('!');
    let number = lisp.root(number);
    assert!(lisp.call("SET-MACRO-CHARACTER", &[&bang, &number]).is_err());
    let mut lisp = Lisp::new();
    let bang = lisp.character('!');
    let number = lisp.root(Word::fixnum(1));
    assert!(lisp.call("GET-MACRO-CHARACTER", &[&bang, &number]).is_err());
}

#[test]
fn macro_character_queries_cover_every_kind_of_entry() {
    let mut lisp = Lisp::new();
    let nil = lisp.root(Word::NIL);
    let letter = lisp.character('a');
    let wide = lisp.character('λ');
    let bang = lisp.character('!');
    for character in [&letter, &wide] {
        let found = lisp.call("GET-MACRO-CHARACTER", &[character]).unwrap();
        assert_eq!(found.first(), Some(&Word::NIL));
    }
    lisp.first("MAKE-DISPATCH-MACRO-CHARACTER", &[&bang]);
    let dispatcher = lisp.first("GET-MACRO-CHARACTER", &[&bang]);
    assert_ne!(dispatcher.get(), nil.get());
    let semicolon = lisp.character(';');
    let copy = lisp.first("COPY-READTABLE", &[]);
    lisp.first("SET-SYNTAX-FROM-CHAR", &[&bang, &semicolon, &copy, &nil]);
    lisp.first("SET-SYNTAX-FROM-CHAR", &[&wide, &semicolon]);
    lisp.first("SET-SYNTAX-FROM-CHAR", &[&bang, &wide]);
    let found = lisp.call("GET-MACRO-CHARACTER", &[&bang]).unwrap();
    assert_eq!(found.first(), Some(&Word::NIL));
}

#[test]
fn the_dispatch_function_of_a_character_can_be_called_directly() {
    let mut lisp = Lisp::new();
    let lambda_list = LambdaList::with_optional(PARAMETERS, &[NUMBER]);
    let function = lisp.install("ARGUMENT-NUMBER", lambda_list, argument_number);
    let hash = lisp.character('#');
    let bang = lisp.character('!');
    let question = lisp.character('?');
    lisp.first("MAKE-DISPATCH-MACRO-CHARACTER", &[&bang]);
    lisp.first(
        "SET-DISPATCH-MACRO-CHARACTER",
        &[&bang, &question, &function],
    );
    let dispatcher = lisp.first("GET-MACRO-CHARACTER", &[&bang]);
    let call = |lisp: &mut Lisp, text: &str, character: &HeapRootedWord| {
        let stream = lisp.stream(text);
        let arguments = [stream.get(), character.get()];
        let mut values = MultipleValues::default();
        let designator = FunctionDesignator::try_from_word(&lisp.ctx, dispatcher.get()).unwrap();
        BuiltinFunctionCaller.call_function(
            &mut lisp.ctx,
            &lisp.runtime,
            designator,
            FunctionArguments::new(&arguments),
            &mut values,
        )
    };
    assert_eq!(call(&mut lisp, "7?", &bang), Ok(Word::fixnum(7)));
    assert_eq!(call(&mut lisp, "x1F", &hash), Ok(Word::fixnum(31)));
    let letter = lisp.character('a');
    assert!(call(&mut lisp, "?", &letter).is_err());
}

#[test]
fn read_reports_a_terminal_designator_and_malformed_input() {
    let mut lisp = Lisp::new();
    let stream = lisp.stream("8");
    let variable = lisp.symbol("COMMON-LISP", "*TERMINAL-IO*");
    set_symbol_value(&mut lisp.ctx, variable, stream.get()).unwrap();
    let truth = lisp.root(Word::TRUE);
    assert_eq!(lisp.first("READ", &[&truth]).get(), Word::fixnum(8));
    let stream = lisp.stream(")");
    assert!(lisp.call("READ", &[&stream]).is_err());
}

#[test]
fn the_rust_macro_api_installs_and_removes_entries() {
    let mut lisp = Lisp::new();
    let lambda_list = LambdaList::fixed(PARAMETERS);
    let function = lisp.install("NEXT-FORM", lambda_list, next_form);
    let ctx = &mut lisp.ctx;
    let runtime = &lisp.runtime;
    let options = ncl_reader::ReadOptions::standard(ctx, runtime).unwrap();
    let root = HeapRootedWord::new(ctx, options.readtable().object().as_word()).unwrap();
    let table = || ncl_reader::Readtable::from(ncl_readtables::Readtable::from_word(root.get()));
    let kind = ncl_reader::CustomMacroKind::NonTerminating;
    for ch in ['(', 'a', 'λ'] {
        assert_eq!(get_macro_character(ctx, table(), ch), Ok(None));
    }
    set_macro_character(ctx, runtime, table(), '!', Some(function.get()), kind).unwrap();
    assert_eq!(
        get_macro_character(ctx, table(), '!'),
        Ok(Some(function.get()))
    );
    set_macro_character(ctx, runtime, table(), '!', None, kind).unwrap();
    assert_eq!(get_macro_character(ctx, table(), '!'), Ok(None));
    set_macro_character(ctx, runtime, table(), 'λ', None, kind).unwrap();
    make_dispatch_macro_character(ctx, runtime, table(), 'λ', kind).unwrap();
    make_dispatch_macro_character(ctx, runtime, table(), '#', kind).unwrap();
    assert_eq!(
        get_dispatch_macro_character(ctx, table(), '(', '?'),
        Err(ncl_reader::ReadError::NotDispatchMacro('('))
    );
    set_dispatch_macro_character(ctx, runtime, table(), '#', '?', function.get()).unwrap();
    assert_eq!(
        get_dispatch_macro_character(ctx, table(), '#', '?'),
        Ok(Some(function.get()))
    );
    set_dispatch_macro_character(ctx, runtime, table(), '#', '?', Word::NIL).unwrap();
    assert_eq!(
        get_dispatch_macro_character(ctx, table(), '#', '?'),
        Ok(None)
    );
    set_dispatch_macro_character(ctx, runtime, table(), '#', 'λ', function.get()).unwrap();
    assert_eq!(
        get_dispatch_macro_character(ctx, table(), '#', 'λ'),
        Ok(None)
    );
    set_syntax_from_char(ctx, runtime, 'λ', 'a', table(), table()).unwrap();
}
