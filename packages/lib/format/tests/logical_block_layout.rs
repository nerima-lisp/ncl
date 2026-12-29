//! Layout directives inside logical blocks, for strings and pretty streams.

#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect to keep fixture failures local."
)]

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues,
    ObjectError, Package, Parameter, ParameterType, Runtime, RustBuiltin, ThreadContext, Word,
    make_cons, make_simple_vector, make_string, rplacd, set_symbol_special, set_symbol_value,
    string_length, string_ref,
};

const PPRINT_BLOCK: (&str, &str) = ("NCL-EXT", "%PPRINT-LOGICAL-BLOCK");
const BLOCK_BODY_PARAMETERS: &[Parameter] = &[Parameter {
    name: BuiltinName::new("STREAM"),
    ty: ParameterType::Any,
}];

const DIRECTIVE_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("OBJECT"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("COLON"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("AT-SIGN"),
        ty: ParameterType::Any,
    },
];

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
        ncl_printer::register(&mut ctx, &runtime).expect("printer");
        ncl_lib_format::register(&runtime, &mut ctx).expect("format");
        let mut lisp = Self { runtime, ctx };
        let descriptor = Builtin {
            lambda_list: LambdaList::fixed(BLOCK_BODY_PARAMETERS),
            convention: BuiltinConvention::Direct(Arity::exact(1)),
        };
        lisp.runtime
            .register_builtin(
                &mut lisp.ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("BLOCK-BODY")),
                BuiltinImplementation::direct(descriptor, block_body),
            )
            .expect("register body");
        lisp.set("*PRINT-PRETTY*", Word::TRUE);
        lisp.set("*PRINT-MISER-WIDTH*", Word::NIL);
        lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(100));
        lisp
    }

    /// Define a function for `~/name/` in `NCL-TEST`.
    fn define(&mut self, name: BuiltinName, function: RustBuiltin) {
        let descriptor = Builtin {
            lambda_list: LambdaList::fixed(DIRECTIVE_PARAMETERS),
            convention: BuiltinConvention::Direct(Arity::exact(4)),
        };
        self.runtime
            .register_builtin(
                &mut self.ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclTest, name),
                BuiltinImplementation::direct(descriptor, function),
            )
            .expect("register function");
    }

    fn set(&mut self, name: &str, value: Word) {
        let package = self
            .runtime
            .find_package(&self.ctx, "COMMON-LISP")
            .expect("COMMON-LISP");
        let (symbol, _) = Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .expect("intern variable");
        set_symbol_special(&mut self.ctx, symbol, true).expect("mark special");
        set_symbol_value(&mut self.ctx, symbol, value).expect("set variable");
    }

    fn string(&mut self, text: &str) -> HeapRootedWord {
        let characters = text.chars().collect::<Vec<_>>();
        let word = make_string(&mut self.ctx, &self.runtime, &characters).expect("string");
        HeapRootedWord::new(&self.ctx, word).expect("root string")
    }

    fn call(&mut self, name: (&str, &str), arguments: &[Word]) -> Result<Word, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, name.0, name.1)
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)?;
        self.runtime
            .call_builtin(&mut self.ctx, function, arguments)
    }

    fn text(&self, word: Word) -> String {
        (0..string_length(&self.ctx, word).expect("length"))
            .map(|index| string_ref(&self.ctx, word, index).expect("character"))
            .collect()
    }

    /// `(format nil control 1 2 3)`.
    fn format(&mut self, control: &str) -> String {
        let control = self.string(control);
        let arguments = [
            Word::NIL,
            control.get(),
            Word::fixnum(1),
            Word::fixnum(2),
            Word::fixnum(3),
        ];
        let word = self
            .call(("COMMON-LISP", "FORMAT"), &arguments)
            .expect("format");
        self.text(word)
    }

    fn cons(&mut self, head: Word, tail: Word) -> HeapRootedWord {
        let word = make_cons(&mut self.ctx, &self.runtime, head, tail).expect("cons");
        HeapRootedWord::new(&self.ctx, word).expect("root cons")
    }

    /// `(format nil control object)`.
    fn format_object(&mut self, control: &str, object: &HeapRootedWord) -> String {
        let control = self.string(control);
        let arguments = [Word::NIL, control.get(), object.get()];
        let word = self
            .call(("COMMON-LISP", "FORMAT"), &arguments)
            .expect("format");
        self.text(word)
    }

    /// The output of `(pprint-fill stream object)`.
    fn pprint_fill(&mut self, object: &HeapRootedWord) -> String {
        let stream = self
            .call(("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM"), &[])
            .expect("stream");
        let stream = HeapRootedWord::new(&self.ctx, stream).expect("root stream");
        let arguments = [stream.get(), object.get()];
        self.call(("COMMON-LISP", "PPRINT-FILL"), &arguments)
            .expect("pprint-fill");
        let word = self
            .call(("COMMON-LISP", "GET-OUTPUT-STREAM-STRING"), &[stream.get()])
            .expect("output");
        self.text(word)
    }

    /// Run `control` on the stream of a `pprint-logical-block` with `prefix`.
    fn format_in_block(&mut self, prefix: &str, control: &str) -> String {
        let control = self.string(control);
        self.set("*FORMAT-CONTROL*", control.get());
        let stream = self
            .call(("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM"), &[])
            .expect("stream");
        let stream = HeapRootedWord::new(&self.ctx, stream).expect("root stream");
        let prefix = self.string(prefix);
        let suffix = self.string("");
        let body = self
            .runtime
            .function(&mut self.ctx, "NCL-TEST", "BLOCK-BODY")
            .expect("body");
        let arguments = [
            stream.get(),
            Word::NIL,
            prefix.get(),
            Word::NIL,
            suffix.get(),
            body,
        ];
        self.call(PPRINT_BLOCK, &arguments).expect("logical block");
        let word = self
            .call(("COMMON-LISP", "GET-OUTPUT-STREAM-STRING"), &[stream.get()])
            .expect("output");
        self.text(word)
    }
}

/// `(format stream *format-control* 1 2 3)`.
fn block_body(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = HeapRootedWord::new(ctx, arguments.required(0)?)?;
    let format = runtime
        .function(ctx, "COMMON-LISP", "FORMAT")
        .ok_or(ObjectError::UndefinedFunction)
        .and_then(FunctionObject::try_from)?;
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, "*FORMAT-CONTROL*")?;
    let control = ncl_object::symbol_value(ctx, symbol)?;
    let call = [
        stream.get(),
        control,
        Word::fixnum(1),
        Word::fixnum(2),
        Word::fixnum(3),
    ];
    runtime.call_builtin(ctx, format, &call)
}

#[test] // CLHS 22.3.5.1/.2: a section that does not fit breaks at its newlines.
fn conditional_newlines_break_a_block_that_does_not_fit() {
    let mut lisp = Lisp::new();
    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(2));
    for (control, expected) in [
        ("~@<~@{~A~^ ~_~}~:>", "1\n2\n3"),
        ("~:@<~@{~A~^ ~_~}~:>", "(1\n 2\n 3)"),
        ("~@:<~@{~A~^ ~}~:>", "(1 2 3)"),
        ("~@:<~@{~A~^    ~:_~}~:>", "(1\n 2\n 3)"),
        ("~@<~@{~A~^ ~@_~}~:>", "1 2 3"),
    ] {
        assert_eq!(lisp.format(control), expected, "{control}");
    }
    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(100));
    for control in ["~@<~@{~A~^ ~_~}~:>", "~@<~@{~A~^ ~:_~}~:>"] {
        assert_eq!(lisp.format(control), "1 2 3", "{control}");
    }
}

#[test] // CLHS 22.3.5.2: ~:@> breaks after groups of blanks, but not after ~Newline.
fn a_fill_body_breaks_after_the_blanks_of_its_literal_text() {
    let mut lisp = Lisp::new();
    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(3));
    for (control, expected) in [
        ("~:@<~@{~A~^   ~}~:@>", "(1\n 2\n 3)"),
        ("~@<**~@;~@{~A~^  ~}~;XX~:@>", "**1\n**2\n**3XX"),
        ("~@<ab ~A~:@>", "ab\n1"),
        ("~@<ab~:\n   ~A~:@>", "ab   1"),
        ("~@<ab~:\n   c d~:@>", "ab   c\nd"),
        ("~@<~(AB CD~)~:@>", "ab\ncd"),
        ("~@<ab~@<c d~:>~:@>", "abc d"),
    ] {
        assert_eq!(lisp.format(control), expected, "{control:?}");
    }
}

#[test] // CLHS 22.3.5.2: the body does not contain the text of a nested control string.
fn a_fill_body_does_not_reach_an_argument_control() {
    let mut lisp = Lisp::new();
    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(3));
    let nested = lisp.string("ab cd");
    for (control, expected) in [("~@<~@?~:@>", "ab cd"), ("~@<~1@{~:}~:@>", "ab cd")] {
        let control_word = lisp.string(control);
        let arguments = [Word::NIL, control_word.get(), nested.get(), Word::fixnum(1)];
        let word = lisp
            .call(("COMMON-LISP", "FORMAT"), &arguments)
            .expect("format");
        assert_eq!(lisp.text(word), expected, "{control}");
    }
}

#[test] // CLHS 22.3.8.1: ~( converts the text of a block and keeps its layout.
fn case_conversion_keeps_the_layout_of_the_enclosing_block() {
    let mut lisp = Lisp::new();
    for (control, expected) in [
        ("~@<~(AB~2I~:@_CD~)~:>", "ab\n  cd"),
        ("~@<~:@(\u{df}~:@_x~)~:>", "SS\nX"),
        ("~@<~:(ab ~:@_cd~)~:>", "Ab\nCd"),
        ("~@<~@(ab~:@_cd~)~:>", "Ab\ncd"),
        ("~@<~:@(~@<p~@;a~:@_b~:>~)~:>", "PA\nPB"),
        ("~(~@<AB~:@_CD~:>~)", "ab\ncd"),
        ("~@<~(A~%~)~&b~:>", "a\nb"),
    ] {
        assert_eq!(lisp.format(control), expected, "{control}");
    }
}

#[test] // CLHS 22.3.6.1: tab stops inside a block count from the laid out column.
fn tabs_in_a_block_follow_the_line_breaks() {
    let mut lisp = Lisp::new();
    for (control, expected) in [
        ("~@<abc~:@_d~4Te~:>", "abc\nd   e"),
        ("~@<abc~:@_d~2,4@Te~:>", "abc\nd   e"),
        ("a~@<bc~_d~4:Te~:>", "abcd   e"),
        ("a~@<bc~_d~1,4:@Te~:>", "abcd   e"),
        ("~@<~0,0T~&b~:>", "b"),
        ("~@<a~%~1T~&b~:>", "a\n \nb"),
    ] {
        assert_eq!(lisp.format(control), expected, "{control}");
    }
}

#[test] // CLHS 22.3.5: the directives act on the block that owns the stream.
fn directives_record_in_the_block_of_a_pretty_stream() {
    let mut lisp = Lisp::new();
    for (control, expected) in [
        ("a~:@_b", "(a\n b"),
        ("a~2I~:@_b", "(a\n   b"),
        ("a~3:Tb", "(a  b"),
        ("a~4Tb", "(a  b"),
        ("a~@<b~:@_c~:>", "(ab\n  c"),
        ("plain", "(plain"),
    ] {
        assert_eq!(lisp.format_in_block("(", control), expected, "{control}");
    }
    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(3));
    assert_eq!(lisp.format_in_block("(", "ab ~_cd"), "(ab\n cd");
}

#[test] // CLHS 22.3.5: without pretty printing the directives have no effect.
fn directives_have_no_effect_when_pretty_printing_is_off() {
    let mut lisp = Lisp::new();
    lisp.set("*PRINT-PRETTY*", Word::NIL);
    for control in ["a~:@_b", "a~2:I~:@_b", "a~10,20:@Tb", "a~10:Tb"] {
        assert_eq!(lisp.format_in_block("(", control), "(ab", "{control}");
        assert_eq!(lisp.format(control), "ab", "{control}");
    }
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: one block and its parts share the labels.
fn a_block_labels_the_objects_its_elements_share() {
    let mut lisp = Lisp::new();
    let part = lisp.cons(Word::fixnum(0), Word::NIL);
    let rest = lisp.cons(part.get(), Word::NIL);
    let twice = lisp.cons(part.get(), rest.get());
    let dotted = lisp.cons(part.get(), part.get());
    let cycle = lisp.cons(Word::fixnum(0), Word::NIL);
    rplacd(&mut lisp.ctx, cycle.get(), cycle.get()).expect("close the cycle");
    let elements = "~:<~@{~A~^ ~}~:>";

    lisp.set("*PRINT-CIRCLE*", Word::TRUE);
    for (control, object, expected) in [
        (elements, &twice, "(#1=(0) #1#)"),
        (elements, &dotted, "(#1=(0) . #1#)"),
        (elements, &cycle, "#1=(0 . #1#)"),
        ("~:<~(~@{~A~^ ~}~)~:>", &cycle, "#1=(0 . #1#)"),
        ("~:<~:<~A~:> ~:<~A~:>~:>", &twice, "(#1=(0) #1#)"),
        ("~:<~@<[~;~@{~A~^ ~}~;]~:>~:>", &cycle, "#1=([0 . #1#])"),
    ] {
        assert_eq!(lisp.format_object(control, object), expected, "{control}");
    }
    assert_eq!(lisp.pprint_fill(&twice), "(#1=(0) #1#)");
    assert_eq!(lisp.pprint_fill(&dotted), "(#1=(0) . #1#)");
    assert_eq!(lisp.pprint_fill(&cycle), "#1=(0 . #1#)");

    lisp.set("*PRINT-CIRCLE*", Word::NIL);
    assert_eq!(lisp.format_object(elements, &twice), "((0) (0))");
    assert_eq!(lisp.format_object(elements, &dotted), "((0) 0)");
    assert_eq!(lisp.pprint_fill(&dotted), "((0) 0)");
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*, *PRINT-LENGTH*: an element that *PRINT-LENGTH* hides is not shared.
fn hidden_elements_do_not_give_a_label() {
    let mut lisp = Lisp::new();
    let part = lisp.cons(Word::fixnum(1), Word::NIL);
    let rest = lisp.cons(Word::fixnum(2), part.get());
    let object = lisp.cons(part.get(), rest.get());
    lisp.set("*PRINT-CIRCLE*", Word::TRUE);
    for (length, expected) in [
        (1, "((1) ...)"),
        (2, "((1) 2 ...)"),
        (3, "(#1=(1) 2 . #1#)"),
    ] {
        lisp.set("*PRINT-LENGTH*", Word::fixnum(length));
        assert_eq!(lisp.pprint_fill(&object), expected, "{length}");
    }
}

/// `(write-string (prin1-to-string object) stream)`, for the `~/name/` directive.
fn write_as_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = HeapRootedWord::new(ctx, arguments.required(0)?)?;
    let object = HeapRootedWord::new(ctx, arguments.required(1)?)?;
    let mut call = |name: &str, words: &[Word]| {
        let function = runtime
            .function(ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction)
            .and_then(FunctionObject::try_from)?;
        runtime.call_builtin(ctx, function, words)
    };
    let text = call("PRIN1-TO-STRING", &[object.get()])?;
    call("WRITE-STRING", &[text, stream.get()])
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: a string made in the body of a block is separate output.
fn a_string_made_in_a_block_does_not_share_its_labels() {
    let mut lisp = Lisp::new();
    lisp.define(BuiltinName::new("AS-STRING"), write_as_string);
    let part = lisp.cons(Word::fixnum(0), Word::NIL);
    let last = lisp.cons(part.get(), Word::NIL);
    let rest = lisp.cons(part.get(), last.get());
    let object = lisp.cons(part.get(), rest.get());
    lisp.set("*PRINT-CIRCLE*", Word::TRUE);
    for (control, expected) in [
        ("~:<~/NCL-TEST::AS-STRING/ ~S ~S~:>", "((0) #1=(0) #1#)"),
        ("~:<~S ~/NCL-TEST::AS-STRING/ ~S~:>", "(#1=(0) (0) #1#)"),
    ] {
        assert_eq!(lisp.format_object(control, &object), expected, "{control}");
    }
}

fn write_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let words = [arguments.required(1)?, arguments.required(0)?];
    let function = runtime
        .function(ctx, "COMMON-LISP", "PRIN1")
        .ok_or(ObjectError::UndefinedFunction)
        .and_then(FunctionObject::try_from)?;
    runtime.call_builtin(ctx, function, &words)
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*, 22.3.6.2: justified text is part of the block.
fn a_function_called_in_justified_text_shares_the_labels_of_the_block() {
    let mut lisp = Lisp::new();
    lisp.define(BuiltinName::new("WRITE-OBJECT"), write_object);
    let part = lisp.cons(Word::fixnum(1), Word::NIL);
    let rest = lisp.cons(part.get(), Word::NIL);
    let object = lisp.cons(part.get(), rest.get());
    lisp.set("*PRINT-CIRCLE*", Word::TRUE);
    for (control, expected) in [
        ("~:<~S ~<~/NCL-TEST::WRITE-OBJECT/~>~:>", "(#1=(1) #1#)"),
        ("~:<~<~/NCL-TEST::WRITE-OBJECT/~> ~S~:>", "(#1=(1) #1#)"),
    ] {
        assert_eq!(lisp.format_object(control, &object), expected, "{control}");
    }
}

#[test] // CLHS *PRINT-READABLY*: it overrides *PRINT-ARRAY* and *PRINT-LENGTH*.
fn readable_blocks_label_what_the_other_variables_would_hide() {
    let mut lisp = Lisp::new();
    let part = lisp.cons(Word::fixnum(1), Word::NIL);
    let vector = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &[part.get()]).expect("vector");
    let vector = HeapRootedWord::new(&lisp.ctx, vector).expect("root vector");
    let rest = lisp.cons(part.get(), Word::NIL);
    let object = lisp.cons(vector.get(), rest.get());
    lisp.set("*PRINT-CIRCLE*", Word::TRUE);
    lisp.set("*PRINT-READABLY*", Word::TRUE);
    lisp.set("*PRINT-ARRAY*", Word::NIL);
    lisp.set("*PRINT-LENGTH*", Word::fixnum(0));
    assert_eq!(
        lisp.format_object("~:<~S ~S~:>", &object),
        "(#(#1=(1)) #1#)"
    );
}

#[test] // CLHS 22.3.5, 22.3.7.6: a function called in a block writes to that block.
fn functions_called_in_a_block_keep_their_layout_operators() {
    let mut lisp = Lisp::new();
    let control = lisp.string("a~2I~:@_b~A");
    lisp.set("*FORMAT-CONTROL*", control.get());
    let body = lisp
        .runtime
        .function(&mut lisp.ctx, "NCL-TEST", "BLOCK-BODY")
        .expect("body");
    let body = HeapRootedWord::new(&lisp.ctx, body).expect("root body");
    for (control, expected) in [
        ("~@<x~?~:>", "xa\n  b1"),
        ("~@<~(X~?~)~:>", "xa\n  b1"),
        ("x~?", "xab1"),
    ] {
        let control_word = lisp.string(control);
        let arguments = [Word::NIL, control_word.get(), body.get(), Word::NIL];
        let word = lisp
            .call(("COMMON-LISP", "FORMAT"), &arguments)
            .expect("format");
        assert_eq!(lisp.text(word), expected, "{control}");
    }

    lisp.set("*PRINT-RIGHT-MARGIN*", Word::fixnum(4));
    let rest = lisp.cons(Word::fixnum(2), Word::NIL);
    let object = lisp.cons(Word::fixnum(1), rest.get());
    for (control, expected) in [
        ("~@<ab~/COMMON-LISP:PPRINT-FILL/~:>", "ab1\n  2"),
        ("~@<ab~:/COMMON-LISP:PPRINT-FILL/~:>", "ab(1\n   2)"),
    ] {
        assert_eq!(lisp.format_object(control, &object), expected, "{control}");
    }
}
