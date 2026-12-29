#![expect(
    clippy::unwrap_used,
    reason = "tests assert composite-stream and sequence results"
)]
//! Composite streams and sequence I/O under GC stress.

use ncl_arrays::{
    ArrayElementType as GeneralElementType, ArrayOptions, array_row_major_ref, make_array,
};
use ncl_object::{
    ArrayElementType, FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    make_cons, make_simple_vector, make_specialized_array, push_root, set_symbol_special,
    set_symbol_value, simple_vector_ref, specialized_array_ref, string_length, string_ref,
};

#[path = "support/stream_options.rs"]
mod stream_options;

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
    roots: Vec<&'static mut Word>,
}

impl Lisp {
    fn new() -> Self {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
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
        let slot = Box::leak(Box::new(value));
        let _token = push_root(&mut self.ctx, slot);
        self.roots.push(slot);
        self.roots.len() - 1
    }

    fn get(&self, index: usize) -> Word {
        *self.roots[index]
    }

    /// Call with rooted arguments, read only after the function lookup has allocated.
    fn try_apply(&mut self, name: &str, args: &[usize]) -> Result<Word, ObjectError> {
        let function = FunctionObject::try_from(
            self.runtime
                .function(&mut self.ctx, "COMMON-LISP", name)
                .unwrap(),
        )
        .unwrap();
        let args: Vec<_> = args.iter().map(|index| self.get(*index)).collect();
        self.runtime.call_builtin(&mut self.ctx, function, &args)
    }

    fn apply(&mut self, name: &str, args: &[usize]) -> Word {
        self.try_apply(name, args)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"))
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
        let package = self.keep(package);
        let (symbol, _) = Package::from_word(self.get(package))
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
fn string_sequence_ranges_and_broadcast_preserve_chunk_boundaries() {
    let mut lisp = Lisp::new();
    let first = lisp.output();
    let second = lisp.output();
    let broadcast = lisp.make("MAKE-BROADCAST-STREAM", &[first, second]);
    let source = lisp.string(&format!("x{}λ\ny", "a".repeat(65_535)));
    let start = lisp.symbol("KEYWORD", "START");
    let end = lisp.symbol("KEYWORD", "END");
    let one = lisp.keep(Word::fixnum(1));
    let boundary = lisp.keep(Word::fixnum(65_537));
    let empty = lisp.keep(Word::fixnum(3));
    lisp.apply("WRITE-SEQUENCE", &[source, first, start, empty, end, empty]);
    lisp.apply(
        "WRITE-SEQUENCE",
        &[source, first, start, one, end, boundary],
    );
    let expected = format!("{}λ", "a".repeat(65_535));
    assert_eq!(lisp.written(first), expected);
    assert_eq!(lisp.written(first), "");
    let text = lisp.string("λ\n");
    lisp.apply("WRITE-STRING", &[text, broadcast]);
    assert_eq!(lisp.written(first), "λ\n");
    assert_eq!(lisp.written(second), "λ\n");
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
    let nil = lisp.keep(Word::NIL);
    let truth = lisp.keep(Word::TRUE);
    let next = lisp.apply("PEEK-CHAR", &[nil, two_way]);
    assert_eq!(next, character('b'));
    assert_eq!(lisp.apply("READ-CHAR", &[two_way]), character('b'));
    let b = lisp.keep(character('b'));
    lisp.apply("UNREAD-CHAR", &[b, two_way]);
    let line = lisp.apply("READ-LINE", &[two_way]);
    assert_eq!(lisp.text(line), "b");
    assert_eq!(lisp.apply("READ-CHAR", &[two_way]), character('c'));
    assert_eq!(lisp.apply("LISTEN", &[two_way]), Word::NIL);
    let end = lisp.apply("READ-CHAR", &[two_way, nil, truth]);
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
    let truth = lisp.keep(Word::TRUE);
    let peeked = lisp.apply("PEEK-CHAR", &[truth, echo]);
    assert_eq!(peeked, character('x'));
    assert_eq!(lisp.written(output), "  ");
    assert_eq!(lisp.apply("READ-CHAR", &[echo]), character('x'));
    let x = lisp.keep(character('x'));
    lisp.apply("UNREAD-CHAR", &[x, echo]);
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
    assert_eq!(
        lisp.try_apply("WRITE-STRING", &[text, synonym]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn constructors_reject_wrong_arguments() {
    let mut lisp = Lisp::new();
    let input = lisp.input("a");
    let output = lisp.output();
    let one = lisp.keep(Word::fixnum(1));
    for (name, args) in [
        ("MAKE-BROADCAST-STREAM", vec![input]),
        ("MAKE-CONCATENATED-STREAM", vec![output]),
        ("MAKE-TWO-WAY-STREAM", vec![output, output]),
        ("MAKE-ECHO-STREAM", vec![input, input]),
        ("MAKE-SYNONYM-STREAM", vec![one]),
        ("BROADCAST-STREAM-STREAMS", vec![input]),
        ("TWO-WAY-STREAM-INPUT-STREAM", vec![one]),
        ("LISTEN", vec![one]),
    ] {
        assert!(lisp.try_apply(name, &args).is_err(), "{name}");
    }
}

#[test]
fn concatenated_input_stream_rejects_string_output() {
    let mut lisp = Lisp::new();
    let input = lisp.input("a");
    let concatenated = lisp.make("MAKE-CONCATENATED-STREAM", &[input]);
    let text = lisp.string("text");
    assert_eq!(
        lisp.try_apply("WRITE-STRING", &[text, concatenated]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn broadcast_output_stream_rejects_character_input() {
    let mut lisp = Lisp::new();
    let output = lisp.output();
    let broadcast = lisp.make("MAKE-BROADCAST-STREAM", &[output]);
    let nil = lisp.keep(Word::NIL);
    let character = lisp.keep(character('a'));
    for (name, args) in [
        ("READ-CHAR", vec![broadcast]),
        ("PEEK-CHAR", vec![nil, broadcast]),
        ("UNREAD-CHAR", vec![character, broadcast]),
    ] {
        assert_eq!(lisp.try_apply(name, &args), Err(ObjectError::TypeError));
    }
}

#[test]
fn sequences_move_through_strings_vectors_lists_and_byte_arrays() {
    let mut lisp = Lisp::new();
    let output = lisp.output();
    let text = lisp.string("hello");
    let start = lisp.symbol("KEYWORD", "START");
    let end = lisp.symbol("KEYWORD", "END");
    let one = lisp.keep(Word::fixnum(1));
    let nil = lisp.keep(Word::NIL);
    lisp.apply("WRITE-SEQUENCE", &[text, output, start, one, end, nil]);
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
fn sequences_move_through_a_general_vector() {
    let mut lisp = Lisp::new();
    ncl_arrays::register_layouts(&lisp.runtime).unwrap();
    let options = ArrayOptions {
        element_type: GeneralElementType::T,
        initial_element: Word::NIL,
        adjustable: true,
        fill_pointer: Some(2),
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let vector = make_array(&mut lisp.ctx, &lisp.runtime, &[3], options).unwrap();
    let vector = lisp.keep(vector);
    let input = lisp.input("abc");
    assert_eq!(
        lisp.apply("READ-SEQUENCE", &[vector, input]),
        Word::fixnum(2)
    );
    assert_eq!(
        array_row_major_ref(&lisp.ctx, lisp.get(vector), 0),
        Ok(character('a'))
    );
    assert_eq!(
        array_row_major_ref(&lisp.ctx, lisp.get(vector), 1),
        Ok(character('b'))
    );
    let output = lisp.output();
    lisp.apply("WRITE-SEQUENCE", &[vector, output]);
    assert_eq!(lisp.written(output), "ab");
}

#[test]
fn multidimensional_arrays_are_rejected_without_changing_data_or_streams() {
    let mut lisp = Lisp::new();
    ncl_arrays::register_layouts(&lisp.runtime).unwrap();
    let array = make_array(
        &mut lisp.ctx,
        &lisp.runtime,
        &[2, 2],
        ArrayOptions {
            element_type: GeneralElementType::T,
            initial_element: Word::fixnum(7),
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    let array = lisp.keep(array);
    let input = lisp.input("ab");
    let output = lisp.output();
    let original = lisp.string("original");
    lisp.apply("WRITE-STRING", &[original, output]);

    assert_eq!(
        lisp.try_apply("READ-SEQUENCE", &[array, input]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        lisp.try_apply("WRITE-SEQUENCE", &[array, output]),
        Err(ObjectError::TypeError)
    );
    for index in 0..4 {
        assert_eq!(
            array_row_major_ref(&lisp.ctx, lisp.get(array), index),
            Ok(Word::fixnum(7))
        );
    }
    assert_eq!(lisp.apply("READ-CHAR", &[input]), character('a'));
    assert_eq!(lisp.written(output), "original");
}

#[test]
fn read_sequence_rejects_characters_in_a_fixnum_vector() {
    let mut lisp = Lisp::new();
    ncl_arrays::register_layouts(&lisp.runtime).unwrap();
    let vector = make_array(
        &mut lisp.ctx,
        &lisp.runtime,
        &[2],
        ArrayOptions {
            element_type: GeneralElementType::Fixnum,
            initial_element: Word::fixnum(7),
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    let vector = lisp.keep(vector);
    let input = lisp.input("ab");
    assert_eq!(
        lisp.try_apply("READ-SEQUENCE", &[vector, input]),
        Err(ObjectError::TypeError)
    );
    for index in 0..2 {
        assert_eq!(
            array_row_major_ref(&lisp.ctx, lisp.get(vector), index),
            Ok(Word::fixnum(7))
        );
    }
}

#[test]
fn read_sequence_rejects_bytes_in_a_character_vector() {
    let mut lisp = Lisp::new();
    ncl_arrays::register_layouts(&lisp.runtime).unwrap();
    let vector = make_array(
        &mut lisp.ctx,
        &lisp.runtime,
        &[2],
        ArrayOptions {
            element_type: GeneralElementType::Character,
            initial_element: character('z'),
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    let vector = lisp.keep(vector);
    let path = std::env::temp_dir().join(format!("ncl-sequence-byte-{}", std::process::id()));
    std::fs::write(&path, [65_u8]).unwrap();
    let name = lisp.string(path.to_str().unwrap());
    let element_type = lisp.symbol("KEYWORD", "ELEMENT-TYPE");
    let byte = lisp.symbol("COMMON-LISP", "UNSIGNED-BYTE");
    let width = make_cons(&mut lisp.ctx, &lisp.runtime, Word::fixnum(8), Word::NIL).unwrap();
    let width = lisp.keep(width);
    let (byte, width) = (lisp.get(byte), lisp.get(width));
    let byte_type = make_cons(&mut lisp.ctx, &lisp.runtime, byte, width).unwrap();
    let byte_type = lisp.keep(byte_type);
    let input = lisp.make("OPEN", &[name, element_type, byte_type]);
    assert_eq!(
        lisp.try_apply("READ-SEQUENCE", &[vector, input]),
        Err(ObjectError::TypeError)
    );
    for index in 0..2 {
        assert_eq!(
            array_row_major_ref(&lisp.ctx, lisp.get(vector), index),
            Ok(character('z'))
        );
    }
    lisp.apply("CLOSE", &[input]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn write_sequence_rejects_a_dotted_list_without_changing_it_or_the_stream() {
    let mut lisp = Lisp::new();
    let dotted = make_cons(
        &mut lisp.ctx,
        &lisp.runtime,
        character('a'),
        Word::fixnum(7),
    )
    .unwrap();
    let dotted = lisp.keep(dotted);
    let output = lisp.output();
    let original = lisp.string("original");
    lisp.apply("WRITE-STRING", &[original, output]);
    assert_eq!(
        lisp.try_apply("WRITE-SEQUENCE", &[dotted, output]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(car(&lisp.ctx, lisp.get(dotted)), Ok(character('a')));
    assert_eq!(cdr(&lisp.ctx, lisp.get(dotted)), Ok(Word::fixnum(7)));
    assert_eq!(lisp.written(output), "original");
}

#[test]
fn sequences_accept_lists_and_reject_unsupported_values() {
    let mut lisp = Lisp::new();
    let output = lisp.output();

    let input = lisp.input("f");
    let cell = make_cons(&mut lisp.ctx, &lisp.runtime, Word::NIL, Word::NIL).unwrap();
    let cell = lisp.keep(cell);
    lisp.apply("READ-SEQUENCE", &[cell, input]);
    assert_eq!(car(&lisp.ctx, lisp.get(cell)), Ok(character('f')));
    assert_eq!(cdr(&lisp.ctx, lisp.get(cell)), Ok(Word::NIL));
    lisp.apply("WRITE-SEQUENCE", &[cell, output]);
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
    assert!(lisp.try_apply("WRITE-SEQUENCE", &[bits, output]).is_err());
    let one = lisp.keep(Word::fixnum(1));
    assert!(lisp.try_apply("WRITE-SEQUENCE", &[one, output]).is_err());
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
    assert_eq!(
        lisp.apply("READ-SEQUENCE", &[vector, input]),
        Word::fixnum(2)
    );
    assert_eq!(
        simple_vector_ref(&lisp.ctx, lisp.get(vector), 0),
        Ok(Word::fixnum(7))
    );
    std::fs::remove_file(&path).unwrap();
}
