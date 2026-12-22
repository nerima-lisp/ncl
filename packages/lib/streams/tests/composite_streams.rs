#![expect(
    clippy::unwrap_used,
    reason = "tests assert composite-stream and sequence results"
)]
//! Composite streams and sequence I/O under GC stress.

use ncl_object::{
    ArrayElementType, FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    make_cons, make_simple_vector, make_specialized_array, push_root, set_symbol_special,
    set_symbol_value, simple_vector_ref, specialized_array_ref, string_length, string_ref,
};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
    roots: Vec<Box<Word>>,
}

impl Lisp {
    fn new() -> Self {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_lib_streams::register(&runtime).unwrap();
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        Self {
            runtime,
            ctx,
            roots: Vec::new(),
        }
    }

    /// Root a value for the life of the test and return its root index.
    fn keep(&mut self, value: Word) -> usize {
        let mut slot = Box::new(value);
        let _token = push_root(&mut self.ctx, &mut slot);
        self.roots.push(slot);
        self.roots.len() - 1
    }

    fn get(&self, index: usize) -> Word {
        *self.roots[index]
    }

    fn try_call(&mut self, name: &str, args: &[Word]) -> Result<Word, ObjectError> {
        let function = FunctionObject::try_from(
            self.runtime
                .function(&mut self.ctx, "COMMON-LISP", name)
                .unwrap(),
        )
        .unwrap();
        self.runtime.call_builtin(&mut self.ctx, function, args)
    }

    fn call(&mut self, name: &str, args: &[Word]) -> Word {
        self.try_call(name, args)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"))
    }

    /// Call with arguments taken from roots, so earlier allocations cannot stale them.
    fn apply(&mut self, name: &str, args: &[usize]) -> Word {
        let args: Vec<_> = args.iter().map(|index| self.get(*index)).collect();
        self.call(name, &args)
    }

    fn make(&mut self, name: &str, args: &[usize]) -> usize {
        let value = self.apply(name, args);
        self.keep(value)
    }

    fn string(&mut self, text: &str) -> usize {
        let characters: Vec<_> = text.chars().collect();
        let value = ncl_object::make_string(&mut self.ctx, &self.runtime, &characters).unwrap();
        self.keep(value)
    }

    fn input(&mut self, text: &str) -> usize {
        let string = self.string(text);
        self.make("MAKE-STRING-INPUT-STREAM", &[string])
    }

    fn output(&mut self) -> usize {
        self.make("MAKE-STRING-OUTPUT-STREAM", &[])
    }

    fn text(&self, value: Word) -> String {
        (0..string_length(&self.ctx, value).unwrap())
            .map(|index| string_ref(&self.ctx, value, index).unwrap())
            .collect()
    }

    fn written(&mut self, stream: usize) -> String {
        let value = self.apply("GET-OUTPUT-STREAM-STRING", &[stream]);
        self.text(value)
    }

    fn symbol(&mut self, package: &str, name: &str) -> usize {
        let package = self.runtime.ensure_package(&mut self.ctx, package).unwrap();
        let (symbol, _) = Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .unwrap();
        self.keep(symbol)
    }
}

fn character(value: char) -> Word {
    Word::character(u32::from(value))
}

#[test]
fn every_extended_builtin_is_registered() {
    let mut lisp = Lisp::new();
    for name in ncl_lib_streams::registration::EXTENDED_BUILTINS {
        assert!(
            lisp.runtime
                .function(&mut lisp.ctx, "COMMON-LISP", name)
                .is_some(),
            "{name}"
        );
    }
}

#[test]
fn broadcast_writes_every_component_and_reports_the_last() {
    let mut lisp = Lisp::new();
    let first = lisp.output();
    let second = lisp.output();
    let broadcast = lisp.make("MAKE-BROADCAST-STREAM", &[first, second]);
    let text = lisp.string("ab");
    lisp.apply("WRITE-STRING", &[text, broadcast]);
    assert_eq!(lisp.apply("FRESH-LINE", &[broadcast]), Word::TRUE);
    assert_eq!(lisp.apply("FRESH-LINE", &[broadcast]), Word::NIL);
    lisp.apply("FINISH-OUTPUT", &[broadcast]);
    lisp.apply("FORCE-OUTPUT", &[broadcast]);
    lisp.apply("CLEAR-OUTPUT", &[broadcast]);
    assert_eq!(lisp.written(first), "ab\n");
    assert_eq!(lisp.written(second), "ab\n");
    let streams = lisp.apply("BROADCAST-STREAM-STREAMS", &[broadcast]);
    assert_eq!(car(&lisp.ctx, streams), Ok(lisp.get(first)));
    assert_eq!(lisp.apply("OUTPUT-STREAM-P", &[broadcast]), Word::TRUE);
    assert_eq!(lisp.apply("INPUT-STREAM-P", &[broadcast]), Word::NIL);

    let empty = lisp.make("MAKE-BROADCAST-STREAM", &[]);
    lisp.apply("WRITE-STRING", &[text, empty]);
    assert_eq!(lisp.apply("FILE-LENGTH", &[empty]), Word::fixnum(0));
    assert_eq!(lisp.apply("FILE-POSITION", &[empty]), Word::fixnum(0));
    assert_eq!(
        lisp.apply("FILE-STRING-LENGTH", &[empty, text]),
        Word::fixnum(1)
    );
    assert_eq!(lisp.apply("STREAM-ELEMENT-TYPE", &[empty]), Word::TRUE);
    let default = lisp.symbol("KEYWORD", "DEFAULT");
    assert_eq!(
        lisp.apply("STREAM-EXTERNAL-FORMAT", &[empty]),
        lisp.get(default)
    );
}

#[test]
fn two_way_and_concatenated_route_input() {
    let mut lisp = Lisp::new();
    let head = lisp.input("a");
    let tail = lisp.input("b\nc");
    let joined = lisp.make("MAKE-CONCATENATED-STREAM", &[head, tail]);
    let output = lisp.output();
    let two_way = lisp.make("MAKE-TWO-WAY-STREAM", &[joined, output]);
    assert_eq!(lisp.apply("LISTEN", &[two_way]), Word::TRUE);
    assert_eq!(lisp.apply("READ-CHAR", &[two_way]), character('a'));
    let next = lisp.call("PEEK-CHAR", &[Word::NIL, lisp.get(two_way)]);
    assert_eq!(next, character('b'));
    assert_eq!(lisp.apply("READ-CHAR", &[two_way]), character('b'));
    lisp.call("UNREAD-CHAR", &[character('b'), lisp.get(two_way)]);
    let line = lisp.apply("READ-LINE", &[two_way]);
    assert_eq!(lisp.text(line), "b");
    assert_eq!(lisp.apply("READ-CHAR", &[two_way]), character('c'));
    assert_eq!(lisp.apply("LISTEN", &[two_way]), Word::NIL);
    let end = lisp.call("READ-CHAR", &[lisp.get(two_way), Word::NIL, Word::TRUE]);
    assert_eq!(end, Word::TRUE);
    assert_eq!(
        lisp.apply("CONCATENATED-STREAM-STREAMS", &[joined]),
        Word::NIL
    );
    assert_eq!(
        lisp.apply("TWO-WAY-STREAM-INPUT-STREAM", &[two_way]),
        lisp.get(joined)
    );
    assert_eq!(
        lisp.apply("TWO-WAY-STREAM-OUTPUT-STREAM", &[two_way]),
        lisp.get(output)
    );
    assert_eq!(lisp.apply("FILE-POSITION", &[two_way]), Word::NIL);
    lisp.apply("CLEAR-INPUT", &[two_way]);
    lisp.apply("CLOSE", &[two_way]);
    assert_eq!(lisp.apply("OPEN-STREAM-P", &[two_way]), Word::NIL);
    assert_eq!(lisp.apply("OPEN-STREAM-P", &[output]), Word::TRUE);
}

#[test]
fn echo_copies_each_character_once() {
    let mut lisp = Lisp::new();
    let input = lisp.input("  xy");
    let output = lisp.output();
    let echo = lisp.make("MAKE-ECHO-STREAM", &[input, output]);
    let peeked = lisp.call("PEEK-CHAR", &[Word::TRUE, lisp.get(echo)]);
    assert_eq!(peeked, character('x'));
    assert_eq!(lisp.written(output), "  ");
    assert_eq!(lisp.apply("READ-CHAR", &[echo]), character('x'));
    lisp.call("UNREAD-CHAR", &[character('x'), lisp.get(echo)]);
    assert_eq!(lisp.apply("READ-CHAR", &[echo]), character('x'));
    assert_eq!(lisp.apply("READ-CHAR", &[echo]), character('y'));
    assert_eq!(lisp.written(output), "xy");
    assert_eq!(
        lisp.apply("ECHO-STREAM-INPUT-STREAM", &[echo]),
        lisp.get(input)
    );
    assert_eq!(
        lisp.apply("ECHO-STREAM-OUTPUT-STREAM", &[echo]),
        lisp.get(output)
    );
}

#[test]
fn synonym_follows_the_current_symbol_value() {
    let mut lisp = Lisp::new();
    let symbol = lisp.symbol("COMMON-LISP", "*NCL-SYNONYM-TARGET*");
    let name = lisp.get(symbol);
    set_symbol_special(&mut lisp.ctx, name, true).unwrap();
    let first = lisp.output();
    let second = lisp.output();
    let synonym = lisp.make("MAKE-SYNONYM-STREAM", &[symbol]);
    let text = lisp.string("z");
    for target in [first, second] {
        let (name, value) = (lisp.get(symbol), lisp.get(target));
        set_symbol_value(&mut lisp.ctx, name, value).unwrap();
        lisp.apply("WRITE-STRING", &[text, synonym]);
        assert_eq!(lisp.written(target), "z");
    }
    assert_eq!(lisp.apply("OUTPUT-STREAM-P", &[synonym]), Word::TRUE);
    assert_eq!(
        lisp.apply("SYNONYM-STREAM-SYMBOL", &[synonym]),
        lisp.get(symbol)
    );
    let (name, value) = (lisp.get(symbol), lisp.get(synonym));
    set_symbol_value(&mut lisp.ctx, name, value).unwrap();
    let args = [lisp.get(text), lisp.get(synonym)];
    assert_eq!(
        lisp.try_call("WRITE-STRING", &args),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn constructors_reject_wrong_arguments() {
    let mut lisp = Lisp::new();
    let input = lisp.input("a");
    let output = lisp.output();
    let (input, output) = (lisp.get(input), lisp.get(output));
    for (name, args) in [
        ("MAKE-BROADCAST-STREAM", vec![input]),
        ("MAKE-CONCATENATED-STREAM", vec![output]),
        ("MAKE-TWO-WAY-STREAM", vec![output, output]),
        ("MAKE-ECHO-STREAM", vec![input, input]),
        ("MAKE-SYNONYM-STREAM", vec![Word::fixnum(1)]),
        ("BROADCAST-STREAM-STREAMS", vec![input]),
        ("TWO-WAY-STREAM-INPUT-STREAM", vec![Word::fixnum(1)]),
        ("LISTEN", vec![Word::fixnum(1)]),
    ] {
        assert!(lisp.try_call(name, &args).is_err(), "{name}");
    }
}

#[test]
fn sequences_move_through_strings_vectors_lists_and_byte_arrays() {
    let mut lisp = Lisp::new();
    let output = lisp.output();
    let text = lisp.string("hello");
    let start = lisp.symbol("KEYWORD", "START");
    let end = lisp.symbol("KEYWORD", "END");
    let args = [
        lisp.get(text),
        lisp.get(output),
        lisp.get(start),
        Word::fixnum(1),
        lisp.get(end),
        Word::NIL,
    ];
    lisp.call("WRITE-SEQUENCE", &args);
    assert_eq!(lisp.written(output), "ello");

    let input = lisp.input("abc");
    let buffer = lisp.string("-----");
    assert_eq!(
        lisp.apply("READ-SEQUENCE", &[buffer, input]),
        Word::fixnum(3)
    );
    assert_eq!(lisp.text(lisp.get(buffer)), "abc--");

    let input = lisp.input("de");
    let vector = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &[Word::NIL, Word::NIL]).unwrap();
    let vector = lisp.keep(vector);
    assert_eq!(
        lisp.apply("READ-SEQUENCE", &[vector, input]),
        Word::fixnum(2)
    );
    assert_eq!(
        simple_vector_ref(&lisp.ctx, lisp.get(vector), 1),
        Ok(character('e'))
    );
    lisp.apply("WRITE-SEQUENCE", &[vector, output]);
    assert_eq!(lisp.written(output), "de");
}

#[test]
fn sequences_accept_lists_and_reject_unsupported_values() {
    let mut lisp = Lisp::new();
    let output = lisp.output();

    let input = lisp.input("f");
    let list = make_cons(&mut lisp.ctx, &lisp.runtime, Word::NIL, Word::NIL).unwrap();
    let list = lisp.keep(list);
    lisp.apply("READ-SEQUENCE", &[list, input]);
    assert_eq!(car(&lisp.ctx, lisp.get(list)), Ok(character('f')));
    assert_eq!(cdr(&lisp.ctx, lisp.get(list)), Ok(Word::NIL));
    lisp.apply("WRITE-SEQUENCE", &[list, output]);
    assert_eq!(lisp.written(output), "f");

    let bits = make_specialized_array(
        &mut lisp.ctx,
        &lisp.runtime,
        ArrayElementType::Unsigned,
        &[Word::fixnum(1)],
    )
    .unwrap();
    let bits = lisp.keep(bits);
    assert_eq!(
        specialized_array_ref(&lisp.ctx, lisp.get(bits), 0),
        Ok(Word::fixnum(1))
    );
    let args = [lisp.get(bits), lisp.get(output)];
    assert!(lisp.try_call("WRITE-SEQUENCE", &args).is_err());
    let args = [Word::fixnum(1), lisp.get(output)];
    assert!(lisp.try_call("WRITE-SEQUENCE", &args).is_err());
}

#[test]
fn binary_files_keep_their_element_type() {
    let mut lisp = Lisp::new();
    let path = std::env::temp_dir().join(format!("ncl-composite-{}", std::process::id()));
    std::fs::write(&path, [7_u8, 8]).unwrap();
    let name = lisp.string(path.to_str().unwrap());
    let element_type_key = lisp.symbol("KEYWORD", "ELEMENT-TYPE");
    let byte_type = lisp.symbol("COMMON-LISP", "UNSIGNED-BYTE");
    let input = lisp.make("OPEN", &[name, element_type_key, byte_type]);
    assert_eq!(
        lisp.apply("STREAM-ELEMENT-TYPE", &[input]),
        lisp.get(byte_type)
    );
    let output = lisp.output();
    let echo = lisp.make("MAKE-ECHO-STREAM", &[input, output]);
    assert_eq!(
        lisp.apply("STREAM-ELEMENT-TYPE", &[echo]),
        lisp.get(byte_type)
    );
    let vector = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &[Word::NIL, Word::NIL]).unwrap();
    let vector = lisp.keep(vector);
    let args = [lisp.get(vector), lisp.get(input)];
    assert_eq!(lisp.call("READ-SEQUENCE", &args), Word::fixnum(2));
    assert_eq!(
        simple_vector_ref(&lisp.ctx, lisp.get(vector), 0),
        Ok(Word::fixnum(7))
    );
    std::fs::remove_file(&path).unwrap();
}
