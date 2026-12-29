//! Writes that a stream rejects because of the value or its own state, and what reaches its file.

#![expect(clippy::unwrap_used, reason = "tests assert on rejected writes")]

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_cons,
    make_simple_vector, make_string, simple_vector_set,
};
use ncl_streams::{Stream, make_stream, stream_state};
use std::path::{Path, PathBuf};

const FILE_OUTPUT: i64 = -4;
const FILE_IO: i64 = -5;
/// The element slots of a stream of characters, of octets, and of 16-bit integers.
const CHARACTERS: Word = Word::fixnum(0);
const OCTETS: Word = Word::fixnum(9);
const DOUBLE_OCTETS: Word = Word::fixnum(17);

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    let function = FunctionObject::try_from(word).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn stream_over(runtime: &Runtime, ctx: &mut ThreadContext, state: &[Word]) -> Word {
    let state = make_simple_vector(ctx, runtime, state).unwrap();
    make_stream(
        ctx,
        runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        state,
        Word::NIL,
    )
    .unwrap()
    .into()
}

#[test]
fn write_byte_rejects_a_value_outside_one_octet() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    let stream = stream_over(&runtime, &mut ctx, &[Word::fixnum(0), Word::fixnum(0)]);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "WRITE-BYTE",
            &[Word::fixnum(256), stream]
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn write_char_rejects_a_stream_whose_position_is_not_a_fixnum() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    // State kind 0 is a data stream and -2 is a string output stream.
    for kind in [0, -2] {
        let stream = stream_over(
            &runtime,
            &mut ctx,
            &[Word::fixnum(kind), Word::NIL, Word::NIL],
        );
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                "WRITE-CHAR",
                &[Word::character(u32::from('a')), stream]
            ),
            Err(ObjectError::Layout)
        );
    }
}

fn session() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn character(value: char) -> Word {
    Word::character(u32::from(value))
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>()).unwrap()
}

fn keyword(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
    let package = runtime.ensure_package(ctx, "KEYWORD").unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ncl-{name}-{}", std::process::id()))
}

/// A stream of `kind` that writes to `file` from the octet at `position`.
fn file_stream(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    kind: i64,
    file: &Path,
    position: i64,
    element: Word,
) -> Word {
    let path = string(runtime, ctx, file.to_str().unwrap());
    let direction_key = keyword(runtime, ctx, "DIRECTION");
    let direction = keyword(runtime, ctx, if kind == FILE_IO { "IO" } else { "OUTPUT" });
    let exists_key = keyword(runtime, ctx, "IF-EXISTS");
    let overwrite = keyword(runtime, ctx, "OVERWRITE");
    let stream = call(
        runtime,
        ctx,
        "OPEN",
        &[path, direction_key, direction, exists_key, overwrite],
    )
    .unwrap();
    let state = stream_state(ctx, Stream::from_word(stream)).unwrap();
    simple_vector_set(ctx, state, 1, Word::fixnum(position)).unwrap();
    simple_vector_set(ctx, state, 4, element).unwrap();
    stream
}

fn file_position(runtime: &Runtime, ctx: &mut ThreadContext, stream: Word) -> Option<i64> {
    call(runtime, ctx, "FILE-POSITION", &[stream])
        .unwrap()
        .as_fixnum()
}

#[cfg(target_os = "linux")]
#[test]
fn unbuffered_file_reports_full_device_writes_before_force_output() {
    use std::io::Write;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    assert_eq!(
        file.write_all(b"x").unwrap_err().kind(),
        std::io::ErrorKind::StorageFull
    );
    assert!(file.flush().is_ok());

    let (runtime, mut ctx) = session();
    let stream = file_stream(
        &runtime,
        &mut ctx,
        FILE_OUTPUT,
        Path::new("/dev/full"),
        0,
        CHARACTERS,
    );
    assert!(call(&runtime, &mut ctx, "WRITE-CHAR", &[character('x'), stream]).is_err());
    assert_eq!(file_position(&runtime, &mut ctx, stream), Some(0));
    assert!(call(&runtime, &mut ctx, "FORCE-OUTPUT", &[stream]).is_ok());
    assert!(call(&runtime, &mut ctx, "CLOSE", &[stream]).is_ok());
}

#[test]
fn write_string_encodes_its_range_at_the_file_position() {
    let (runtime, mut ctx) = session();
    let file = temporary("write-string-range");
    for kind in [FILE_OUTPUT, FILE_IO] {
        std::fs::write(&file, "0123456789abc").unwrap();
        let stream = file_stream(&runtime, &mut ctx, kind, &file, 2, CHARACTERS);
        let text = string(&runtime, &mut ctx, "aé漢😀b");
        let start = keyword(&runtime, &mut ctx, "START");
        let end = keyword(&runtime, &mut ctx, "END");
        let range = [text, stream, start, Word::fixnum(1), end, Word::fixnum(4)];
        assert_eq!(call(&runtime, &mut ctx, "WRITE-STRING", &range), Ok(text));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "01é漢😀bc");
        assert_eq!(file_position(&runtime, &mut ctx, stream), Some(11));

        let next = string(&runtime, &mut ctx, "z");
        let next = [next, stream];
        assert!(call(&runtime, &mut ctx, "WRITE-STRING", &next).is_ok());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "01é漢😀zc");
        assert_eq!(file_position(&runtime, &mut ctx, stream), Some(12));
    }
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn write_sequence_encodes_characters_and_integers_in_order() {
    let (runtime, mut ctx) = session();
    let file = temporary("write-sequence-order");
    std::fs::write(&file, "").unwrap();
    let stream = file_stream(&runtime, &mut ctx, FILE_OUTPUT, &file, 0, OCTETS);
    let text = string(&runtime, &mut ctx, "é1");
    let mixed = [character('a'), Word::fixnum(255), character('漢')];
    let vector = make_simple_vector(&mut ctx, &runtime, &mixed).unwrap();
    let list = [1, 2, 3].iter().rev().fold(Word::NIL, |rest, value| {
        make_cons(&mut ctx, &runtime, Word::fixnum(*value), rest).unwrap()
    });
    for sequence in [text, vector] {
        assert_eq!(
            call(&runtime, &mut ctx, "WRITE-SEQUENCE", &[sequence, stream]),
            Ok(sequence)
        );
    }
    let start = keyword(&runtime, &mut ctx, "START");
    let tail = [list, stream, start, Word::fixnum(1)];
    assert_eq!(call(&runtime, &mut ctx, "WRITE-SEQUENCE", &tail), Ok(list));
    let expected = ["é1a".as_bytes(), &[255], "漢".as_bytes(), &[2, 3]].concat();
    assert_eq!(std::fs::read(&file).unwrap(), expected);
    assert_eq!(file_position(&runtime, &mut ctx, stream), Some(10));

    std::fs::write(&file, "").unwrap();
    let wide = file_stream(&runtime, &mut ctx, FILE_IO, &file, 0, DOUBLE_OCTETS);
    let values = [Word::fixnum(1), Word::fixnum(0x0203)];
    let values = make_simple_vector(&mut ctx, &runtime, &values).unwrap();
    assert!(call(&runtime, &mut ctx, "WRITE-SEQUENCE", &[values, wide]).is_ok());
    assert_eq!(std::fs::read(&file).unwrap(), [1, 0, 3, 2]);
    assert_eq!(file_position(&runtime, &mut ctx, wide), Some(2));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn write_sequence_stores_the_elements_before_a_refused_one() {
    let (runtime, mut ctx) = session();
    let file = temporary("write-sequence-refused");
    let surrogate = Word::character(0xD800);
    for (element, refused, error) in [
        (OCTETS, Word::fixnum(256), ObjectError::TypeError),
        (OCTETS, Word::fixnum(-1), ObjectError::TypeError),
        (OCTETS, Word::NIL, ObjectError::TypeError),
        (OCTETS, surrogate, ObjectError::TypeError),
        (Word::NIL, Word::fixnum(1), ObjectError::Layout),
    ] {
        std::fs::write(&file, "").unwrap();
        let stream = file_stream(&runtime, &mut ctx, FILE_OUTPUT, &file, 0, element);
        let values = [character('a'), character('é'), refused, character('b')];
        let values = make_simple_vector(&mut ctx, &runtime, &values).unwrap();
        assert_eq!(
            call(&runtime, &mut ctx, "WRITE-SEQUENCE", &[values, stream]),
            Err(error)
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "aé");
        let next = [character('c'), stream];
        assert!(call(&runtime, &mut ctx, "WRITE-CHAR", &next).is_ok());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "aéc");
    }
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_write_to_a_missing_file_fails_unless_it_is_empty() {
    let (runtime, mut ctx) = session();
    let file = temporary("write-missing");
    let path = string(&runtime, &mut ctx, file.to_str().unwrap());
    let stream = stream_over(
        &runtime,
        &mut ctx,
        &[
            Word::fixnum(FILE_OUTPUT),
            Word::fixnum(0),
            path,
            Word::NIL,
            OCTETS,
        ],
    );
    let text = string(&runtime, &mut ctx, "ab");
    let empty = string(&runtime, &mut ctx, "");
    for name in ["WRITE-STRING", "WRITE-SEQUENCE"] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &[text, stream]),
            Err(ObjectError::TypeError),
            "{name}"
        );
        assert_eq!(
            call(&runtime, &mut ctx, name, &[empty, stream]),
            Ok(empty),
            "{name}"
        );
    }
    let [good, bad] = [Word::fixnum(1), Word::fixnum(256)];
    for (values, error) in [
        (&[good, bad][..], ObjectError::TypeError),
        (&[bad, good], ObjectError::TypeError),
    ] {
        let values = make_simple_vector(&mut ctx, &runtime, values).unwrap();
        assert_eq!(
            call(&runtime, &mut ctx, "WRITE-SEQUENCE", &[values, stream]),
            Err(error)
        );
    }
    assert_eq!(file_position(&runtime, &mut ctx, stream), Some(0));
    assert!(!file.exists(), "a refused write created the file");
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_to_a_full_device_keeps_the_file_position() {
    let (runtime, mut ctx) = session();
    let device = Path::new("/dev/full");
    let stream = file_stream(&runtime, &mut ctx, FILE_OUTPUT, device, 0, OCTETS);
    let text = string(&runtime, &mut ctx, "ab");
    for name in ["WRITE-STRING", "WRITE-SEQUENCE"] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &[text, stream]),
            Err(ObjectError::Layout),
            "{name}"
        );
        assert_eq!(file_position(&runtime, &mut ctx, stream), Some(0));
    }
}
