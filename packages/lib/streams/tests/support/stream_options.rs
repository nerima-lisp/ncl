//! OPEN options, positioning, and rejected operations under GC stress.

use super::{Lisp, character};
use ncl_object::{
    ArrayElementType, ObjectError, Word, car, make_simple_vector, make_specialized_array,
    simple_vector_ref, simple_vector_set, specialized_array_ref,
};
use ncl_streams::{Stream, make_stream, stream_state};

impl Lisp {
    fn try_pathname(&mut self, argument: usize) -> Result<Word, ObjectError> {
        let function = ncl_object::FunctionObject::try_from(
            self.runtime
                .function(&mut self.ctx, "NCL-EXT", "%STREAM-PATHNAME")
                .unwrap(),
        )
        .unwrap();
        let argument = self.get(argument);
        self.runtime
            .call_builtin(&mut self.ctx, function, &[argument])
    }
    fn keyword(&mut self, name: &str) -> usize {
        self.symbol("KEYWORD", name)
    }

    fn word(&mut self, value: Word) -> usize {
        self.keep(value)
    }

    /// OPEN `path` with keyword options whose values are keywords.
    fn open(&mut self, path: usize, options: &[(&str, &str)]) -> Result<Word, ObjectError> {
        let mut args = vec![path];
        for (key, value) in options {
            args.push(self.keyword(key));
            args.push(if *value == "NIL" {
                self.word(Word::NIL)
            } else {
                self.keyword(value)
            });
        }
        self.try_apply("OPEN", &args)
    }

    fn rejects(&mut self, name: &str, args: &[usize]) {
        assert!(self.try_apply(name, args).is_err(), "{name}");
    }

    fn raw_stream(&mut self, values: &[Word]) -> usize {
        let state = make_simple_vector(&mut self.ctx, &self.runtime, values).unwrap();
        let state = self.keep(state);
        let state = self.get(state);
        let stream = make_stream(
            &mut self.ctx,
            &self.runtime,
            Word::NIL,
            Word::NIL,
            Word::NIL,
            state,
            Word::NIL,
        )
        .unwrap();
        self.keep(stream.into())
    }
}

#[test]
fn invalid_synonym_rejects_stream_operations() {
    let mut lisp = Lisp::new();
    let name = lisp.symbol("COMMON-LISP-USER", "COVERAGE-INVALID-SYNONYM");
    let name_word = lisp.get(name);
    ncl_object::set_symbol_value(&mut lisp.ctx, name_word, Word::fixnum(42)).unwrap();
    let bad = lisp.make("MAKE-SYNONYM-STREAM", &[name]);
    let output = lisp.output();
    let nil = lisp.word(Word::NIL);
    let letter = lisp.word(character('a'));
    let text = lisp.string("a");
    lisp.rejects("MAKE-TWO-WAY-STREAM", &[bad, output]);
    for operation in [
        "CLEAR-INPUT",
        "CLEAR-OUTPUT",
        "READ-CHAR-NO-HANG",
        "READ-LINE",
        "FILE-LENGTH",
        "INPUT-STREAM-P",
        "OUTPUT-STREAM-P",
    ] {
        lisp.rejects(operation, &[bad]);
    }
    lisp.rejects("PEEK-CHAR", &[nil, bad]);
    lisp.rejects("UNREAD-CHAR", &[letter, bad]);
    lisp.rejects("FILE-STRING-LENGTH", &[bad, text]);
    assert!(lisp.try_pathname(bad).is_err());
}

#[test]
fn malformed_standard_input_rejects_operations_without_reading_stdin() {
    let mut lisp = Lisp::new();
    let f = Word::fixnum;
    let nil = Word::NIL;
    let a = character('a');
    for (state, operation) in [
        (vec![f(-6), f(0)], "LISTEN"),
        (vec![f(-6), f(0), a], "LISTEN"),
        (vec![f(-6), f(0)], "CLEAR-INPUT"),
        (vec![f(-6), f(0), nil], "CLEAR-INPUT"),
        (vec![f(-6), f(0)], "READ-CHAR"),
    ] {
        let stream = lisp.raw_stream(&state);
        lisp.rejects(operation, &[stream]);
    }
    let stream = lisp.raw_stream(&[f(-6), f(0), nil, f(0)]);
    assert_eq!(lisp.apply("CLEAR-INPUT", &[stream]), nil);
    for (state, value) in [
        (vec![f(-6), f(9), nil, f(0)], f(42)),
        (vec![f(-6), nil, nil, f(0)], a),
        (vec![f(-6), f(9)], a),
        (vec![f(-6), f(9), a, f(0)], a),
        (vec![f(-6), f(9), nil], a),
    ] {
        let stream = lisp.raw_stream(&state);
        let value = lisp.word(value);
        lisp.rejects("UNREAD-CHAR", &[value, stream]);
    }
}

#[test]
fn malformed_file_states_reject_operations_and_preserve_live_handle() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("coverage-file-state", b"abc");
    let path = lisp.string(fixture.path().to_str().unwrap());
    let live_word = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let live = lisp.keep(live_word);
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(live))).unwrap();
    let epoch = simple_vector_ref(&lisp.ctx, state, 5).unwrap();
    let f = Word::fixnum;
    let nil = Word::NIL;
    let letter = lisp.word(character('a'));
    let bad_character = lisp.word(f(42));
    lisp.rejects("UNREAD-CHAR", &[bad_character, live]);
    for (state, operation) in [
        (vec![f(-15), f(0)], "LISTEN"),
        (vec![f(-15), f(0), nil, nil, f(0), f(0), f(-1)], "LISTEN"),
        (
            vec![f(-15), f(0), nil, nil, f(0), nil, nil, f(0xC3), nil],
            "READ-CHAR",
        ),
        (vec![f(-15), f(0), f(3), nil, nil], "FILE-LENGTH"),
        (vec![f(-15), f(0), f(3), nil], "FILE-POSITION"),
        (vec![f(-5), f(0), nil, nil, f(0), f(0)], "FINISH-OUTPUT"),
        (vec![f(-15), f(0), nil, nil, f(0), f(0), f(-1)], "CLOSE"),
        (vec![f(-15), f(0), nil, nil, f(0), epoch, f(-1)], "CLOSE"),
        (
            vec![f(-15), f(0), nil, nil, f(0), epoch, Word::TRUE],
            "CLOSE",
        ),
    ] {
        let stream = lisp.raw_stream(&state);
        lisp.rejects(operation, &[stream]);
    }
    for state in [
        vec![f(-15), f(5)],
        vec![f(-15), f(5), nil, nil, f(0), f(0), f(-1)],
    ] {
        let stream = lisp.raw_stream(&state);
        lisp.rejects("UNREAD-CHAR", &[letter, stream]);
    }
    let malformed = lisp.raw_stream(&[f(-3)]);
    assert!(lisp.try_pathname(malformed).is_err());
    assert_eq!(lisp.apply("READ-CHAR", &[live]), character('a'));
    assert_eq!(lisp.apply("CLOSE", &[live]), Word::TRUE);
}

#[test]
fn file_handle_input_reports_eof_after_last_character() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("coverage-handle-eof", b"abc");
    let path = lisp.string(fixture.path().to_str().unwrap());
    let stream = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let stream = lisp.keep(stream);
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
    simple_vector_set(&mut lisp.ctx, state, 0, Word::fixnum(-15)).unwrap();
    for character in ['a', 'b', 'c'] {
        assert_eq!(
            lisp.apply("READ-CHAR", &[stream]),
            super::character(character)
        );
    }
    let nil = lisp.word(Word::NIL);
    let eof = lisp.word(Word::fixnum(123));
    assert_eq!(
        lisp.apply("READ-CHAR", &[stream, nil, eof]),
        Word::fixnum(123)
    );
    lisp.apply("CLOSE", &[stream]);
}

#[test]
fn malformed_string_data_and_position_states_reject_invalid_operations() {
    let mut lisp = Lisp::new();
    let f = Word::fixnum;
    let nil_word = Word::NIL;
    let nil = lisp.word(nil_word);
    let eof = lisp.word(f(123));
    let text = lisp.string("a");
    let stream = lisp.raw_stream(&[f(-1), f(0), lisp.get(text)]);
    assert_eq!(lisp.apply("READ-CHAR", &[stream]), character('a'));
    assert_eq!(lisp.apply("READ-CHAR", &[stream, nil, eof]), f(123));
    let word = lisp.get(text);
    lisp.ctx
        .write_object_slot(word, ncl_object::string_offset::DATA, f(1))
        .unwrap();
    let stream = lisp.raw_stream(&[f(-1), f(0), lisp.get(text)]);
    lisp.rejects("READ-CHAR", &[stream]);
    let word = lisp.get(text);
    lisp.ctx
        .write_object_slot(word, ncl_object::string_offset::DATA, character('a'))
        .unwrap();
    let stream = lisp.raw_stream(&[f(0), f(0), f(65)]);
    assert_eq!(lisp.apply("FILE-LENGTH", &[stream]), f(1));
    assert_eq!(lisp.apply("READ-CHAR", &[stream]), character('A'));
    assert_eq!(lisp.apply("READ-CHAR", &[stream, nil, eof]), f(123));
    let unknown = lisp.raw_stream(&[f(99)]);
    lisp.rejects("TWO-WAY-STREAM-INPUT-STREAM", &[unknown]);
    for extra in [false, true] {
        let mut state = vec![f(-1), f(0), lisp.get(text)];
        if extra {
            state.extend([nil_word, f(0)]);
        }
        let stream = lisp.raw_stream(&state);
        lisp.rejects("FILE-POSITION", &[stream]);
    }
    for state in [vec![f(0), nil_word], vec![f(-2), nil_word]] {
        let stream = lisp.raw_stream(&state);
        lisp.rejects("FILE-POSITION", &[stream]);
    }
    let name = lisp.symbol("COMMON-LISP-USER", "POSITION-BAD-SYNONYM");
    let name_word = lisp.get(name);
    ncl_object::set_symbol_value(&mut lisp.ctx, name_word, f(42)).unwrap();
    let bad = lisp.make("MAKE-SYNONYM-STREAM", &[name]);
    let stream = lisp.raw_stream(&[f(-11), lisp.get(bad), lisp.get(bad)]);
    lisp.rejects("FILE-POSITION", &[stream]);
    let stream = lisp.raw_stream(&[f(-2)]);
    lisp.rejects("CLOSE", &[stream]);
}

#[test]
fn malformed_echo_and_closed_input_reject_reads_and_unreads() {
    let mut lisp = Lisp::new();
    let nil = lisp.word(Word::NIL);
    let letter = lisp.word(character('a'));
    let closed = lisp.input("abc");
    lisp.apply("CLOSE", &[closed]);
    lisp.rejects("PEEK-CHAR", &[nil, closed]);
    lisp.rejects("UNREAD-CHAR", &[letter, closed]);
    let input = lisp.input("abc");
    let output = lisp.output();
    let echo = lisp.make("MAKE-ECHO-STREAM", &[input, output]);
    lisp.rejects("UNREAD-CHAR", &[letter, echo]);
    lisp.apply("CLOSE", &[input]);
    lisp.rejects("READ-CHAR", &[echo]);
    for extra in [false, true] {
        let input = lisp.input("abc");
        let output = lisp.output();
        let mut state = vec![Word::fixnum(-12), lisp.get(input), lisp.get(output)];
        if extra {
            state.push(Word::NIL);
        }
        let echo = lisp.raw_stream(&state);
        lisp.rejects("READ-CHAR", &[echo]);
        let input = lisp.input("abc");
        let output = lisp.output();
        let mut state = vec![Word::fixnum(-12), lisp.get(input), lisp.get(output)];
        if extra {
            state.push(Word::NIL);
        }
        let echo = lisp.raw_stream(&state);
        assert_eq!(lisp.apply("READ-CHAR", &[input]), character('a'));
        lisp.rejects("UNREAD-CHAR", &[letter, echo]);
    }
    for state in [
        vec![Word::fixnum(-14), Word::fixnum(42)],
        vec![Word::fixnum(-14)],
    ] {
        let stream = lisp.raw_stream(&state);
        lisp.rejects("READ-CHAR", &[stream]);
    }
}

#[test]
fn empty_broadcast_has_untracked_line_position() {
    let mut lisp = Lisp::new();
    let broadcast = lisp.make("MAKE-BROADCAST-STREAM", &[]);
    let stream = Stream::from_word(lisp.get(broadcast));
    assert_eq!(
        ncl_lib_streams::character::known_output_line_start(&mut lisp.ctx, &lisp.runtime, stream)
            .unwrap(),
        ncl_lib_streams::character::OutputLineStart::Untracked
    );
}

#[test]
fn open_rejects_invalid_arguments_and_missing_parent() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("coverage-open-errors", b"original");
    let path = lisp.string(fixture.path().to_str().unwrap());
    let number = lisp.word(Word::fixnum(42));
    lisp.rejects("OPEN", &[number]);
    let direction = lisp.keyword("DIRECTION");
    lisp.rejects("OPEN", &[path, direction, number]);
    assert_eq!(std::fs::read(fixture.path()).unwrap(), b"original");
    let missing = fixture.0.join("missing").join("data");
    let missing_path = lisp.string(missing.to_str().unwrap());
    assert!(
        lisp.open(
            missing_path,
            &[("DIRECTION", "OUTPUT"), ("IF-EXISTS", "RENAME")]
        )
        .is_err()
    );
    assert!(!missing.parent().unwrap().exists());
    let character_type = lisp.symbol("COMMON-LISP", "CHARACTER");
    let or = lisp.symbol("COMMON-LISP", "OR");
    let character_word = lisp.get(character_type);
    let tail =
        ncl_object::make_cons(&mut lisp.ctx, &lisp.runtime, character_word, Word::NIL).unwrap();
    let tail = lisp.keep(tail);
    let tail_word = lisp.get(tail);
    ncl_object::rplacd(&mut lisp.ctx, tail_word, tail_word).unwrap();
    let character_word = lisp.get(character_type);
    let tail_word = lisp.get(tail);
    let body =
        ncl_object::make_cons(&mut lisp.ctx, &lisp.runtime, character_word, tail_word).unwrap();
    let body = lisp.keep(body);
    let or_word = lisp.get(or);
    let body_word = lisp.get(body);
    let cyclic = ncl_object::make_cons(&mut lisp.ctx, &lisp.runtime, or_word, body_word).unwrap();
    let cyclic = lisp.keep(cyclic);
    let element_type = lisp.keyword("ELEMENT-TYPE");
    lisp.rejects("OPEN", &[path, element_type, cyclic]);
    assert_eq!(std::fs::read(fixture.path()).unwrap(), b"original");
}

#[cfg(unix)]
#[test]
fn open_input_reports_permission_denied_and_preserves_file() {
    use std::os::unix::fs::PermissionsExt;
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("coverage-open-permissions", b"original");
    let path = lisp.string(fixture.path().to_str().unwrap());
    std::fs::set_permissions(fixture.path(), std::fs::Permissions::from_mode(0o000)).unwrap();
    let probe = std::fs::File::open(fixture.path());
    let result = lisp.open(path, &[("DIRECTION", "INPUT")]);
    std::fs::set_permissions(fixture.path(), std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(probe, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied));
    assert!(result.is_err());
    assert_eq!(std::fs::read(fixture.path()).unwrap(), b"original");
}

#[test]
fn file_attributes_reject_malformed_values_and_overflow() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("coverage-file-attributes", b"original");
    let path = lisp.string(fixture.path().to_str().unwrap());
    let stream = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let stream = lisp.keep(stream);
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
    let original = simple_vector_ref(&lisp.ctx, state, 4).unwrap();
    simple_vector_set(&mut lisp.ctx, state, 4, Word::NIL).unwrap();
    lisp.rejects("FILE-LENGTH", &[stream]);
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
    simple_vector_set(&mut lisp.ctx, state, 4, original).unwrap();
    let number = lisp.word(Word::fixnum(42));
    let text = lisp.string("abc");
    lisp.rejects("FILE-STRING-LENGTH", &[number, text]);
    let invalid = lisp.word(Word::character(0xD800));
    lisp.rejects("FILE-STRING-LENGTH", &[stream, invalid]);
    assert_eq!(lisp.try_pathname(number).unwrap(), Word::NIL);
    lisp.apply("CLOSE", &[stream]);
    assert_eq!(lisp.apply("CLEAR-OUTPUT", &[stream]), Word::NIL);
    let byte = lisp.symbol("COMMON-LISP", "UNSIGNED-BYTE");
    let width =
        ncl_object::make_cons(&mut lisp.ctx, &lisp.runtime, Word::fixnum(64), Word::NIL).unwrap();
    let width = lisp.keep(width);
    let byte_word = lisp.get(byte);
    let width_word = lisp.get(width);
    let byte_type =
        ncl_object::make_cons(&mut lisp.ctx, &lisp.runtime, byte_word, width_word).unwrap();
    let byte_type = lisp.keep(byte_type);
    let element_key = lisp.keyword("ELEMENT-TYPE");
    let direction = lisp.keyword("DIRECTION");
    let io = lisp.keyword("IO");
    let binary = lisp.make("OPEN", &[path, direction, io, element_key, byte_type]);
    let before = lisp.apply("FILE-POSITION", &[binary]);
    let far = lisp.word(Word::fixnum((1_i64 << 62) - 1));
    lisp.rejects("FILE-POSITION", &[binary, far]);
    assert_eq!(lisp.apply("FILE-POSITION", &[binary]), before);
    lisp.apply("CLOSE", &[binary]);
}

fn temporary(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ncl-{name}-{}", std::process::id()))
}

struct OwnedFixture(std::path::PathBuf);

impl OwnedFixture {
    fn new(name: &str, contents: &[u8]) -> Self {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = temporary(&format!("{name}-{unique}"));
        std::fs::create_dir(&directory).unwrap();
        let fixture = Self(directory);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(fixture.path())
            .unwrap();
        std::io::Write::write_all(&mut file, contents).unwrap();
        fixture
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.join("data")
    }
}

impl Drop for OwnedFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.path());
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[test]
fn position_and_interactive_queries_reject_closed_or_invalid_streams() {
    let mut lisp = Lisp::new();
    let input = lisp.input("abc");
    lisp.apply("CLOSE", &[input]);
    lisp.rejects("FILE-POSITION", &[input]);

    let name = lisp.symbol("COMMON-LISP-USER", "INVALID-SYNONYM-SOURCE");
    let name_word = lisp.get(name);
    ncl_object::set_symbol_value(&mut lisp.ctx, name_word, Word::fixnum(42)).unwrap();
    let synonym = lisp.make("MAKE-SYNONYM-STREAM", &[name]);
    lisp.rejects("FILE-POSITION", &[synonym]);
    lisp.rejects("INTERACTIVE-STREAM-P", &[synonym]);
}

#[test]
fn malformed_handle_identifiers_reject_io_without_touching_the_file() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("malformed-handle-identifiers", b"unchanged");
    let file = fixture.path();
    let path = lisp.string(file.to_str().unwrap());
    let stream = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let stream = lisp.keep(stream);
    let letter = lisp.word(character('x'));
    let byte = lisp.word(Word::fixnum(120));
    let nil = lisp.word(Word::NIL);
    for slot in [5, 6] {
        let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
        let original = simple_vector_ref(&lisp.ctx, state, slot).unwrap();
        simple_vector_set(&mut lisp.ctx, state, slot, Word::NIL).unwrap();
        for name in ["READ-CHAR", "READ-BYTE", "FILE-LENGTH", "FINISH-OUTPUT"] {
            lisp.rejects(name, &[stream]);
        }
        lisp.rejects("PEEK-CHAR", &[nil, stream]);
        lisp.rejects("WRITE-CHAR", &[letter, stream]);
        lisp.rejects("WRITE-BYTE", &[byte, stream]);
        let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
        simple_vector_set(&mut lisp.ctx, state, slot, original).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"unchanged");
    }
    assert_eq!(lisp.apply("READ-CHAR", &[stream]), character('u'));
    assert_eq!(lisp.apply("CLOSE", &[stream]), Word::TRUE);
}

#[test]
fn reading_a_write_only_handle_reports_error_and_keeps_it_usable() {
    let mut lisp = Lisp::new();
    let fixture = OwnedFixture::new("write-only-handle-read-error", b"original");
    let file = fixture.path();
    let path = lisp.string(file.to_str().unwrap());
    let stream = lisp
        .open(path, &[("DIRECTION", "OUTPUT"), ("IF-EXISTS", "OVERWRITE")])
        .unwrap();
    let stream = lisp.keep(stream);
    for input_kind in [-5, -15] {
        let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
        simple_vector_set(&mut lisp.ctx, state, 0, Word::fixnum(input_kind)).unwrap();
        lisp.rejects("READ-CHAR", &[stream]);
        lisp.rejects("READ-BYTE", &[stream]);
        assert_eq!(std::fs::read(&file).unwrap(), b"original");
    }
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(stream))).unwrap();
    simple_vector_set(&mut lisp.ctx, state, 0, Word::fixnum(-4)).unwrap();
    let letter = lisp.word(character('X'));
    assert_eq!(lisp.apply("WRITE-CHAR", &[letter, stream]), character('X'));
    assert_eq!(lisp.apply("CLOSE", &[stream]), Word::TRUE);
    assert_eq!(std::fs::read(&file).unwrap(), b"Xriginal");
}

#[cfg(target_os = "linux")]
#[test]
fn fifo_io_reports_seek_errors_without_hanging() {
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("fifo"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    fn wait_bounded(child: &mut std::process::Child) -> std::process::ExitStatus {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("FIFO test child timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    const CHILD: &str = "NCL_FIFO_IO_TEST_CHILD";
    const PARENT: &str = "NCL_FIFO_IO_TEST_PARENT";
    let is_child = std::env::var(PARENT).is_ok_and(|expected| {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        status
            .lines()
            .find_map(|line| line.strip_prefix("PPid:"))
            .is_some_and(|parent| parent.trim() == expected)
            && expected
                .parse::<u32>()
                .ok()
                .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/exe")).ok())
                .zip(std::env::current_exe().ok())
                .is_some_and(|(parent, current)| parent == current)
    });
    if is_child {
        let mut lisp = Lisp::new();
        let file = std::path::PathBuf::from(std::env::var_os(CHILD).unwrap());
        let path = lisp.string(file.to_str().unwrap());
        let stream = lisp
            .open(path, &[("DIRECTION", "IO"), ("IF-EXISTS", "OVERWRITE")])
            .unwrap();
        let stream = lisp.keep(stream);
        let letter = lisp.word(character('x'));
        let byte = lisp.word(Word::fixnum(120));
        for name in ["READ-CHAR", "READ-BYTE"] {
            lisp.rejects(name, &[stream]);
        }
        lisp.rejects("WRITE-CHAR", &[letter, stream]);
        lisp.rejects("WRITE-BYTE", &[byte, stream]);
        assert_eq!(lisp.apply("FILE-POSITION", &[stream]), Word::fixnum(0));
        assert_eq!(lisp.apply("CLOSE", &[stream]), Word::TRUE);
        println!("fifo seek failures verified");
        return;
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = temporary(&format!("io-fifo-{unique}"));
    std::fs::create_dir(&directory).unwrap();
    let fixture = Fixture(directory);
    let file = fixture.0.join("fifo");
    let mut create = std::process::Command::new("mkfifo")
        .arg(&file)
        .spawn()
        .unwrap();
    assert!(wait_bounded(&mut create).success());
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stream_options::fifo_io_reports_seek_errors_without_hanging",
        ])
        .env(CHILD, &file)
        .env(PARENT, std::process::id().to_string())
        .arg("--nocapture")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_bounded(&mut child).success());
    let mut stdout = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut stdout).unwrap();
    assert!(stdout.contains("fifo seek failures verified"));
}

#[test]
fn open_honors_existence_policies() {
    let mut lisp = Lisp::new();
    let file = temporary("open-policies");
    let _ = std::fs::remove_file(&file);
    let path = lisp.string(file.to_str().unwrap());

    for direction in ["INPUT", "OUTPUT", "IO"] {
        let options = [("DIRECTION", direction), ("IF-DOES-NOT-EXIST", "NIL")];
        assert_eq!(lisp.open(path, &options), Ok(Word::NIL), "{direction}");
        let options = [("DIRECTION", direction), ("IF-DOES-NOT-EXIST", "ERROR")];
        assert!(lisp.open(path, &options).is_err(), "{direction}");
        let options = [("DIRECTION", direction), ("IF-DOES-NOT-EXIST", "CREATE")];
        assert!(lisp.open(path, &options).is_ok(), "{direction}");
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::write(&file, "abc").unwrap();
    for policy in ["APPEND", "OVERWRITE", "SUPERSEDE", "NEW-VERSION", "RENAME"] {
        let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", policy)];
        assert!(lisp.open(path, &options).is_ok(), "{policy}");
    }
    let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", "NIL")];
    assert_eq!(lisp.open(path, &options), Ok(Word::NIL));
    for (key, value) in [
        ("IF-EXISTS", "ERROR"),
        ("IF-EXISTS", "BOGUS"),
        ("IF-DOES-NOT-EXIST", "BOGUS"),
    ] {
        let options = [("DIRECTION", "OUTPUT"), (key, value)];
        assert!(lisp.open(path, &options).is_err(), "{key} {value}");
    }
    let probe = lisp.open(path, &[("DIRECTION", "PROBE")]).unwrap();
    let probe = lisp.keep(probe);
    assert_eq!(lisp.apply("OPEN-STREAM-P", &[probe]), Word::NIL);
    assert!(lisp.open(path, &[("DIRECTION", "BOGUS")]).is_err());
    assert!(lisp.open(path, &[("ELEMENT-TYPE", "DEFAULT")]).is_ok());
    std::fs::remove_file(&file).unwrap();

    assert_eq!(lisp.open(path, &[("DIRECTION", "PROBE")]), Ok(Word::NIL));
    let options = [("DIRECTION", "PROBE"), ("IF-DOES-NOT-EXIST", "ERROR")];
    assert!(lisp.open(path, &options).is_err());
    let options = [("DIRECTION", "PROBE"), ("IF-DOES-NOT-EXIST", "CREATE")];
    assert!(lisp.open(path, &options).is_ok());
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn rename_missing_policies_leave_no_unexpected_files() {
    let mut lisp = Lisp::new();
    let file = temporary("rename-missing-policies");
    let _ = std::fs::remove_file(&file);
    let path = lisp.string(file.to_str().unwrap());
    for direction in ["OUTPUT", "IO"] {
        let options = [
            ("DIRECTION", direction),
            ("IF-EXISTS", "RENAME"),
            ("IF-DOES-NOT-EXIST", "NIL"),
        ];
        assert_eq!(lisp.open(path, &options), Ok(Word::NIL));
        assert!(!file.exists());
        let options = [options[0], options[1], ("IF-DOES-NOT-EXIST", "ERROR")];
        assert!(lisp.open(path, &options).is_err());
        assert!(!file.exists());
        let options = [options[0], options[1], ("IF-DOES-NOT-EXIST", "CREATE")];
        let stream = lisp.open(path, &options).unwrap();
        let stream = lisp.keep(stream);
        assert_eq!(lisp.apply("CLOSE", &[stream]), Word::TRUE);
        assert_eq!(std::fs::read(&file).unwrap(), b"");
        std::fs::remove_file(&file).unwrap();
    }
}

#[test]
fn rename_with_all_backup_names_taken_preserves_every_file() {
    let mut lisp = Lisp::new();
    let directory = temporary("rename-exhausted");
    std::fs::create_dir(&directory).unwrap();
    let file = directory.join("data");
    std::fs::write(&file, b"original").unwrap();
    for index in 0..1024 {
        std::fs::write(
            directory.join(format!("data.ncl-backup-{index}")),
            b"reserved",
        )
        .unwrap();
    }
    let path = lisp.string(file.to_str().unwrap());
    let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", "RENAME")];
    assert!(lisp.open(path, &options).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    for index in 0..1024 {
        assert_eq!(
            std::fs::read(directory.join(format!("data.ncl-backup-{index}"))).unwrap(),
            b"reserved"
        );
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn rename_of_a_directory_preserves_it_and_removes_the_reservation() {
    let mut lisp = Lisp::new();
    let directory = temporary("rename-directory");
    std::fs::create_dir(&directory).unwrap();
    let target = directory.join("data");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("content"), b"original").unwrap();
    let path = lisp.string(target.to_str().unwrap());
    let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", "RENAME")];
    assert!(lisp.open(path, &options).is_err());
    assert_eq!(std::fs::read(target.join("content")).unwrap(), b"original");
    assert!(!directory.join("data.ncl-backup-0").exists());
    std::fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
fn rename_reservation_permission_error_preserves_the_original() {
    use std::os::unix::fs::PermissionsExt;

    let mut lisp = Lisp::new();
    let directory = temporary("rename-permission");
    std::fs::create_dir(&directory).unwrap();
    let file = directory.join("data");
    let reservation = directory.join("data.ncl-backup-0");
    std::fs::write(&file, b"original").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o500)).unwrap();
    let probe = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&reservation);
    let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", "RENAME")];
    let result = lisp.open(path, &options);
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(probe, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied));
    assert!(result.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    assert!(!reservation.exists());
    std::fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
fn rename_does_not_replace_a_dangling_symlink() {
    use std::os::unix::fs::symlink;

    let mut lisp = Lisp::new();
    let directory = temporary("rename-dangling-symlink");
    std::fs::create_dir(&directory).unwrap();
    let target = directory.join("missing");
    let link = directory.join("link");
    symlink(&target, &link).unwrap();
    let path = lisp.string(link.to_str().unwrap());
    for direction in ["OUTPUT", "IO"] {
        let options = [
            ("DIRECTION", direction),
            ("IF-EXISTS", "RENAME"),
            ("IF-DOES-NOT-EXIST", "CREATE"),
        ];
        let stream = lisp.open(path, &options).unwrap();
        let stream = lisp.word(stream);
        lisp.apply("CLOSE", &[stream]);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert!(std::fs::metadata(&target).unwrap().is_file());
        assert!(!directory.join("link.ncl-backup-0").exists());
        std::fs::remove_file(&target).unwrap();
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn opening_a_directory_for_file_io_preserves_its_contents() {
    let mut lisp = Lisp::new();
    let directory = temporary("open-directory-io");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("content"), b"original").unwrap();
    let path = lisp.string(directory.to_str().unwrap());
    for direction in ["INPUT", "OUTPUT", "IO"] {
        let options = [("DIRECTION", direction), ("IF-EXISTS", "OVERWRITE")];
        assert!(lisp.open(path, &options).is_err(), "{direction}");
        assert_eq!(
            std::fs::read(directory.join("content")).unwrap(),
            b"original"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
fn rename_metadata_permission_error_is_not_treated_as_missing() {
    use std::os::unix::fs::PermissionsExt;

    let mut lisp = Lisp::new();
    let directory = temporary("rename-metadata-permission");
    std::fs::create_dir(&directory).unwrap();
    let file = directory.join("data");
    std::fs::write(&file, b"original").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o000)).unwrap();
    let probe = std::fs::metadata(&file);
    let options = [
        ("DIRECTION", "OUTPUT"),
        ("IF-EXISTS", "RENAME"),
        ("IF-DOES-NOT-EXIST", "NIL"),
    ];
    let result = lisp.open(path, &options);
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(probe, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied));
    assert!(result.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn non_symbol_open_options_do_not_modify_the_file() {
    let mut lisp = Lisp::new();
    let file = temporary("open-invalid-policy");
    std::fs::write(&file, b"original").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    let direction = lisp.keyword("DIRECTION");
    let output = lisp.keyword("OUTPUT");
    let invalid = lisp.word(Word::fixnum(42));
    for name in ["IF-EXISTS", "IF-DOES-NOT-EXIST"] {
        let option = lisp.keyword(name);
        lisp.rejects("OPEN", &[path, direction, output, option, invalid]);
        assert_eq!(std::fs::read(&file).unwrap(), b"original");
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn malformed_utf8_is_rejected_for_input_and_io_files() {
    let mut lisp = Lisp::new();
    let file = temporary("malformed-utf8-file");
    for octets in [
        &[0xff][..],
        &[0xc2],
        &[0xe2, 0x28, 0xa1],
        &[0xf4, 0x90, 0x80, 0x80],
    ] {
        for direction in ["INPUT", "IO"] {
            std::fs::write(&file, octets).unwrap();
            let path = lisp.string(file.to_str().unwrap());
            let stream = lisp.open(path, &[("DIRECTION", direction)]).unwrap();
            let stream = lisp.keep(stream);
            lisp.rejects("READ-CHAR", &[stream]);
            assert_eq!(lisp.apply("CLOSE", &[stream]), Word::TRUE);
            assert_eq!(std::fs::read(&file).unwrap(), octets);
        }
    }
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn stale_file_handle_cannot_reach_another_open_stream() {
    let mut lisp = Lisp::new();
    let first = temporary("stale-handle-first");
    let second = temporary("stale-handle-second");
    std::fs::write(&first, b"abc").unwrap();
    std::fs::write(&second, b"xyz").unwrap();
    let first_path = lisp.string(first.to_str().unwrap());
    let second_path = lisp.string(second.to_str().unwrap());
    let first_stream = lisp.open(first_path, &[("DIRECTION", "IO")]).unwrap();
    let first_stream = lisp.keep(first_stream);
    let second_stream = lisp.open(second_path, &[("DIRECTION", "IO")]).unwrap();
    let second_stream = lisp.keep(second_stream);
    let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(first_stream))).unwrap();
    let epoch = simple_vector_ref(&lisp.ctx, state, 5).unwrap();
    let id = simple_vector_ref(&lisp.ctx, state, 6).unwrap();
    let second_state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(second_stream))).unwrap();
    let second_id = simple_vector_ref(&lisp.ctx, second_state, 6).unwrap();
    let stale_epoch = Word::fixnum(epoch.as_fixnum().unwrap() ^ 1);
    let nil = lisp.word(Word::NIL);
    let end = lisp.keyword("END");
    let letter = lisp.word(character('q'));
    let byte = lisp.word(Word::fixnum(113));
    for (bad_epoch, bad_id) in [(stale_epoch, second_id), (epoch, Word::fixnum(-1))] {
        let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(first_stream))).unwrap();
        simple_vector_set(&mut lisp.ctx, state, 5, bad_epoch).unwrap();
        simple_vector_set(&mut lisp.ctx, state, 6, bad_id).unwrap();
        for name in ["READ-CHAR", "READ-BYTE", "FINISH-OUTPUT", "FILE-LENGTH"] {
            lisp.rejects(name, &[first_stream]);
        }
        lisp.rejects("PEEK-CHAR", &[nil, first_stream]);
        lisp.rejects("WRITE-CHAR", &[letter, first_stream]);
        lisp.rejects("WRITE-BYTE", &[byte, first_stream]);
        lisp.rejects("FILE-POSITION", &[first_stream, end]);
        assert_eq!(std::fs::read(&first).unwrap(), b"abc");
        assert_eq!(std::fs::read(&second).unwrap(), b"xyz");
        let state = stream_state(&lisp.ctx, Stream::from_word(lisp.get(first_stream))).unwrap();
        simple_vector_set(&mut lisp.ctx, state, 5, epoch).unwrap();
        simple_vector_set(&mut lisp.ctx, state, 6, id).unwrap();
    }
    let stale_alias = lisp.raw_stream(&[
        Word::fixnum(-5),
        Word::fixnum(0),
        Word::NIL,
        Word::NIL,
        Word::fixnum(0),
        stale_epoch,
        second_id,
    ]);
    lisp.rejects("CLOSE", &[stale_alias]);
    assert_eq!(lisp.apply("OPEN-STREAM-P", &[stale_alias]), Word::NIL);
    assert_eq!(lisp.apply("FILE-LENGTH", &[second_stream]), Word::fixnum(3));
    assert_eq!(lisp.apply("READ-CHAR", &[first_stream]), character('a'));
    assert_eq!(lisp.apply("READ-CHAR", &[second_stream]), character('x'));
    assert_eq!(lisp.apply("CLOSE", &[first_stream]), Word::TRUE);
    for name in ["READ-CHAR", "READ-BYTE", "FINISH-OUTPUT", "FILE-LENGTH"] {
        lisp.rejects(name, &[first_stream]);
    }
    lisp.rejects("WRITE-CHAR", &[letter, first_stream]);
    lisp.rejects("WRITE-BYTE", &[byte, first_stream]);
    assert_eq!(lisp.apply("READ-CHAR", &[second_stream]), character('y'));
    assert_eq!(lisp.apply("CLOSE", &[second_stream]), Word::TRUE);
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(second).unwrap();
}

#[test]
fn input_files_are_read_only_file_streams_and_accept_a_nil_end() {
    let mut lisp = Lisp::new();
    let file = temporary("input-class");
    std::fs::write(&file, "abc").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    let stream = lisp.open(path, &[]).unwrap();
    let stream = lisp.keep(stream);
    let class = ncl_lib_streams::character::stream_class(
        &lisp.ctx,
        ncl_streams::Stream::from_word(lisp.get(stream)),
    )
    .unwrap();
    assert_eq!(class, ncl_lib_streams::character::StreamClass::File);
    let letter = lisp.word(character('x'));
    lisp.rejects("WRITE-CHAR", &[letter, stream]);
    assert_eq!(lisp.apply("READ-CHAR", &[stream]), character('a'));
    assert_eq!(lisp.apply("FILE-LENGTH", &[stream]), Word::fixnum(3));

    let text = lisp.string("abc");
    let start = lisp.word(Word::fixnum(1));
    let end = lisp.word(Word::NIL);
    let input = lisp.make("MAKE-STRING-INPUT-STREAM", &[text, start, end]);
    assert_eq!(lisp.apply("READ-CHAR", &[input]), character('b'));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn file_streams_position_measure_and_round_trip() {
    let mut lisp = Lisp::new();
    let file = temporary("open-positions");
    std::fs::write(&file, "abc").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    let io = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let io = lisp.keep(io);
    assert_eq!(lisp.apply("READ-CHAR", &[io]), character('a'));
    let a = lisp.word(character('a'));
    lisp.apply("UNREAD-CHAR", &[a, io]);
    let two = lisp.word(Word::fixnum(2));
    assert_eq!(lisp.apply("FILE-POSITION", &[io, two]), Word::fixnum(2));
    assert_eq!(lisp.apply("READ-BYTE", &[io]), Word::fixnum(99));
    let nil = lisp.word(Word::NIL);
    assert_eq!(lisp.apply("READ-BYTE", &[io, nil]), Word::NIL);
    assert_eq!(lisp.apply("READ-CHAR", &[io, nil]), Word::NIL);
    lisp.rejects("READ-BYTE", &[io]);
    let byte = lisp.word(Word::fixnum(100));
    lisp.apply("WRITE-BYTE", &[byte, io]);
    lisp.apply("FINISH-OUTPUT", &[io]);
    assert_eq!(lisp.apply("FILE-LENGTH", &[io]), Word::fixnum(4));
    let e = lisp.word(character('é'));
    assert_eq!(lisp.apply("FILE-STRING-LENGTH", &[io, e]), Word::fixnum(2));
    let text = lisp.string("ab");
    assert_eq!(
        lisp.apply("FILE-STRING-LENGTH", &[io, text]),
        Word::fixnum(2)
    );
    let negative = lisp.word(Word::fixnum(-1));
    lisp.rejects("FILE-POSITION", &[io, negative]);
    lisp.rejects("FILE-POSITION", &[io, nil]);
    lisp.apply("CLOSE", &[io]);
    lisp.rejects("FILE-POSITION", &[io]);
    lisp.rejects("FINISH-OUTPUT", &[io]);
    assert_eq!(std::fs::read(&file).unwrap(), b"abcd");

    let input = lisp.open(path, &[]).unwrap();
    let input = lisp.keep(input);
    assert_eq!(lisp.apply("FILE-LENGTH", &[input]), Word::fixnum(4));
    assert_eq!(lisp.apply("FILE-POSITION", &[input, two]), Word::fixnum(2));
    let far = lisp.word(Word::fixnum(9));
    lisp.rejects("FILE-POSITION", &[input, far]);
    let string = lisp.input("x");
    lisp.rejects("FILE-LENGTH", &[string]);
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn standard_streams_accept_output_and_refuse_input_inspection() {
    let mut lisp = Lisp::new();
    let text = lisp.string("");
    let byte = lisp.word(Word::fixnum(10));
    for name in ["*STANDARD-OUTPUT*", "*ERROR-OUTPUT*", "*TERMINAL-IO*"] {
        let symbol = lisp.symbol("COMMON-LISP", name);
        let stream = ncl_object::symbol_value(&lisp.ctx, lisp.get(symbol)).unwrap();
        let stream = lisp.keep(stream);
        lisp.apply("WRITE-STRING", &[text, stream]);
        lisp.apply("TERPRI", &[stream]);
        lisp.apply("WRITE-BYTE", &[byte, stream]);
        lisp.apply("FINISH-OUTPUT", &[stream]);
        let a = lisp.word(character('a'));
        lisp.rejects("UNREAD-CHAR", &[a, stream]);
    }
    let terminal = lisp.symbol("COMMON-LISP", "*TERMINAL-IO*");
    let terminal = ncl_object::symbol_value(&lisp.ctx, lisp.get(terminal)).unwrap();
    let terminal = lisp.keep(terminal);
    assert_eq!(lisp.apply("LISTEN", &[terminal]), Word::NIL);
    let nil = lisp.word(Word::NIL);
    lisp.rejects("PEEK-CHAR", &[nil, terminal]);
    lisp.rejects("GET-OUTPUT-STREAM-STRING", &[terminal]);
}

#[test]
fn end_of_file_and_wrong_directions_are_reported() {
    let mut lisp = Lisp::new();
    let empty = lisp.input("");
    let output = lisp.output();
    let nil = lisp.word(Word::NIL);
    let seven = lisp.word(Word::fixnum(7));
    let letter = lisp.word(character('a'));
    assert_eq!(
        lisp.apply("READ-LINE", &[empty, nil, seven]),
        Word::fixnum(7)
    );
    lisp.rejects("READ-LINE", &[empty]);
    lisp.rejects("PEEK-CHAR", &[nil, empty]);
    lisp.rejects("PEEK-CHAR", &[seven, empty]);
    lisp.rejects("UNREAD-CHAR", &[letter, empty]);
    lisp.rejects("UNREAD-CHAR", &[letter, output]);
    lisp.rejects("READ-CHAR", &[output]);
    lisp.rejects("READ-BYTE", &[empty]);
    lisp.rejects("WRITE-CHAR", &[letter, empty]);
    lisp.rejects("WRITE-CHAR", &[seven, output]);
    lisp.rejects("WRITE-BYTE", &[seven, output]);
    let line = lisp.input("ab\ncd");
    let skip = lisp.word(character('c'));
    assert_eq!(lisp.apply("PEEK-CHAR", &[skip, line]), character('c'));
    lisp.rejects("MAKE-STRING-INPUT-STREAM", &[letter]);
}

#[test]
fn raw_data_streams_bound_their_contents() {
    let mut lisp = Lisp::new();
    let data = lisp.raw_stream(&[Word::fixnum(0), Word::fixnum(0), Word::fixnum(65)]);
    let letter = lisp.word(character('b'));
    lisp.apply("WRITE-CHAR", &[letter, data]);
    lisp.rejects("WRITE-CHAR", &[letter, data]);
    let unknown = lisp.raw_stream(&[Word::fixnum(99)]);
    let nil = lisp.word(Word::NIL);
    lisp.rejects("OPEN-STREAM-P", &[nil]);
    lisp.rejects("LISTEN", &[unknown]);
    let untyped = lisp.raw_stream(&[Word::NIL]);
    lisp.rejects("LISTEN", &[untyped]);
}

#[test]
fn sequences_check_their_shape_and_element_type() {
    let mut lisp = Lisp::new();
    let output = lisp.output();
    let nil = lisp.word(Word::NIL);
    lisp.apply("WRITE-SEQUENCE", &[nil, output]);
    let text = lisp.string("abc");
    let start = lisp.keyword("START");
    let bogus = lisp.keyword("BOGUS");
    let one = lisp.word(Word::fixnum(1));
    let nine = lisp.word(Word::fixnum(9));
    lisp.rejects("WRITE-SEQUENCE", &[text, output, start, nine]);
    lisp.rejects("WRITE-SEQUENCE", &[text, output, bogus, one]);
    lisp.rejects("WRITE-SEQUENCE", &[text, output, start]);
    lisp.rejects("WRITE-SEQUENCE", &[text, output, one, one, one]);
    lisp.rejects("WRITE-SEQUENCE", &[text, output, one, nine]);
    lisp.apply("WRITE-SEQUENCE", &[text, output, start, one]);
    lisp.rejects("WRITE-SEQUENCE", &[output, output]);

    let array = make_specialized_array(
        &mut lisp.ctx,
        &lisp.runtime,
        ArrayElementType::Character,
        &[character('-')],
    )
    .unwrap();
    let array = lisp.keep(array);
    let input = lisp.input("z");
    lisp.apply("READ-SEQUENCE", &[array, input]);
    assert_eq!(
        specialized_array_ref(&lisp.ctx, lisp.get(array), 0),
        Ok(character('z'))
    );
    lisp.apply("WRITE-SEQUENCE", &[array, output]);
    let input = lisp.input("q");
    lisp.rejects("READ-SEQUENCE", &[one, input]);

    let symbol = lisp.symbol("COMMON-LISP", "*NCL-ELEMENT-SYNONYM*");
    let synonym = lisp.make("MAKE-SYNONYM-STREAM", &[symbol]);
    lisp.rejects("LISTEN", &[synonym]);
    let empty = lisp.make("MAKE-CONCATENATED-STREAM", &[]);
    let character_type = lisp.symbol("COMMON-LISP", "CHARACTER");
    assert_eq!(
        lisp.apply("STREAM-ELEMENT-TYPE", &[empty]),
        lisp.get(character_type)
    );
    let head = lisp.input("h");
    let joined = lisp.make("MAKE-CONCATENATED-STREAM", &[head]);
    assert_eq!(
        lisp.apply("STREAM-ELEMENT-TYPE", &[joined]),
        lisp.get(character_type)
    );
    let broadcast = lisp.make("MAKE-BROADCAST-STREAM", &[output]);
    assert_eq!(
        lisp.apply("STREAM-ELEMENT-TYPE", &[broadcast]),
        lisp.get(character_type)
    );
    let streams = lisp.apply("BROADCAST-STREAM-STREAMS", &[broadcast]);
    assert_eq!(car(&lisp.ctx, streams), Ok(lisp.get(output)));
}

#[test]
fn stream_operations_refuse_other_objects() {
    let mut lisp = Lisp::new();
    let three = lisp.word(Word::fixnum(3));
    let nil = lisp.word(Word::NIL);
    let letter = lisp.word(character('a'));
    for name in [
        "CLOSE",
        "FILE-POSITION",
        "FILE-LENGTH",
        "INPUT-STREAM-P",
        "OUTPUT-STREAM-P",
        "OPEN-STREAM-P",
        "INTERACTIVE-STREAM-P",
        "STREAM-ELEMENT-TYPE",
        "STREAM-EXTERNAL-FORMAT",
        "STREAM-ERROR-STREAM",
        "READ-CHAR",
        "READ-CHAR-NO-HANG",
        "READ-LINE",
        "READ-BYTE",
    ] {
        lisp.rejects(name, &[three]);
    }
    lisp.rejects("UNREAD-CHAR", &[letter, three]);
    lisp.rejects("PEEK-CHAR", &[nil, three]);
    assert_eq!(lisp.apply("STREAMP", &[three]), Word::NIL);
}

#[test]
fn end_of_file_returns_the_requested_value() {
    let mut lisp = Lisp::new();
    let nil = lisp.word(Word::NIL);
    let seven = lisp.word(Word::fixnum(7));
    let empty = lisp.input("");
    for name in ["READ-CHAR", "READ-CHAR-NO-HANG", "READ-LINE"] {
        assert_eq!(
            lisp.apply(name, &[empty, nil, seven]),
            Word::fixnum(7),
            "{name}"
        );
        lisp.rejects(name, &[empty]);
    }
    assert_eq!(
        lisp.apply("PEEK-CHAR", &[nil, empty, nil, seven]),
        Word::fixnum(7)
    );
    let blank = lisp.input("  ");
    let truth = lisp.word(Word::TRUE);
    assert_eq!(
        lisp.apply("PEEK-CHAR", &[truth, blank, nil, seven]),
        Word::fixnum(7)
    );
    let unterminated = lisp.input("ab");
    let line = lisp.apply("READ-LINE", &[unterminated]);
    assert_eq!(lisp.text(line), "ab");
}

#[test]
fn string_streams_accept_only_reachable_positions() {
    let mut lisp = Lisp::new();
    let start = lisp.keyword("START");
    let end = lisp.keyword("END");
    let bogus = lisp.keyword("BOGUS");
    let negative = lisp.word(Word::fixnum(-1));
    let letter = lisp.word(character('a'));

    let input = lisp.input("abc");
    assert_eq!(lisp.apply("FILE-POSITION", &[input, end]), Word::fixnum(3));
    assert_eq!(
        lisp.apply("FILE-POSITION", &[input, start]),
        Word::fixnum(0)
    );
    let output = lisp.output();
    assert_eq!(lisp.apply("FILE-POSITION", &[output, end]), Word::TRUE);
    assert_eq!(lisp.apply("FILE-POSITION", &[output, start]), Word::TRUE);
    for stream in [input, output] {
        for position in [bogus, negative, letter] {
            lisp.rejects("FILE-POSITION", &[stream, position]);
        }
    }
}

#[test]
fn an_open_file_remains_accessible_after_its_path_is_removed() {
    let mut lisp = Lisp::new();
    let file = temporary("open-removed");
    std::fs::write(&file, "abc").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    let io = lisp.open(path, &[("DIRECTION", "IO")]).unwrap();
    let io = lisp.keep(io);
    let end = lisp.keyword("END");
    assert_eq!(lisp.apply("FILE-POSITION", &[io, end]), Word::fixnum(3));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let start = lisp.keyword("START");
    assert_eq!(lisp.apply("FILE-POSITION", &[io, start]), Word::fixnum(0));
    assert_eq!(lisp.apply("READ-CHAR", &[io]), character('a'));
    let nil = lisp.word(Word::NIL);
    assert_eq!(lisp.apply("PEEK-CHAR", &[nil, io]), character('b'));
    assert_eq!(lisp.apply("READ-CHAR", &[io]), character('b'));
    let letter = lisp.word(character('X'));
    assert_eq!(lisp.apply("WRITE-CHAR", &[letter, io]), character('X'));
    assert_eq!(lisp.apply("FILE-LENGTH", &[io]), Word::fixnum(3));
    assert_eq!(lisp.apply("CLOSE", &[io]), Word::TRUE);
    assert!(file.is_dir());
    std::fs::remove_dir(&file).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_device_is_reported() {
    let mut lisp = Lisp::new();
    let path = lisp.string("/dev/full");
    let options = [("DIRECTION", "OUTPUT"), ("IF-EXISTS", "OVERWRITE")];
    let output = lisp.open(path, &options).unwrap();
    let output = lisp.keep(output);
    let letter = lisp.word(character('a'));
    lisp.rejects("WRITE-CHAR", &[letter, output]);
    assert_eq!(lisp.apply("FILE-POSITION", &[output]), Word::fixnum(0));
}

#[test]
fn malformed_file_states_are_refused() {
    const FILE_OUTPUT: i64 = -4;
    const FILE_IO: i64 = -5;
    const FILE_INPUT: i64 = -15;

    let mut lisp = Lisp::new();
    let letter = lisp.word(character('a'));
    let byte = lisp.word(Word::fixnum(1));
    let zero = Word::fixnum(0);
    let no_path = Word::fixnum(3);
    for kind in [FILE_OUTPUT, FILE_IO] {
        for fields in [
            &[zero, no_path][..],
            &[zero, no_path, Word::NIL, Word::NIL],
            &[zero, no_path, Word::NIL, zero],
        ] {
            let mut state = vec![Word::fixnum(kind)];
            state.extend_from_slice(fields);
            let stream = lisp.raw_stream(&state);
            lisp.rejects("WRITE-CHAR", &[letter, stream]);
            lisp.rejects("WRITE-BYTE", &[byte, stream]);
            for name in ["FINISH-OUTPUT", "FILE-LENGTH", "CLOSE"] {
                lisp.rejects(name, &[stream]);
            }
        }
    }
    for octet in [Word::NIL, Word::fixnum(-1), Word::fixnum(256)] {
        let state = [Word::fixnum(FILE_INPUT), zero, no_path, Word::NIL, zero];
        let stream = lisp.raw_stream(&[&state[..], &[octet]].concat());
        lisp.rejects("READ-CHAR", &[stream]);
        lisp.rejects("READ-BYTE", &[stream]);
    }

    let file = temporary("malformed-position");
    std::fs::write(&file, "abc").unwrap();
    let path = lisp.string(file.to_str().unwrap());
    let path = lisp.get(path);
    let stream = lisp.raw_stream(&[Word::fixnum(FILE_OUTPUT), Word::NIL, path, Word::NIL, zero]);
    lisp.rejects("WRITE-CHAR", &[letter, stream]);
    assert_eq!(std::fs::read(&file).unwrap(), b"abc");
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_state_without_a_kind_is_refused() {
    const CLOSED: i64 = -3;

    let mut lisp = Lisp::new();
    let empty = lisp.raw_stream(&[]);
    for name in ["CLOSE", "OPEN-STREAM-P", "READ-CHAR", "FINISH-OUTPUT"] {
        lisp.rejects(name, &[empty]);
    }
    let closed = lisp.raw_stream(&[Word::fixnum(CLOSED)]);
    for stream in [empty, closed] {
        let stream = ncl_streams::Stream::from_word(lisp.get(stream));
        assert!(ncl_lib_streams::character::stream_class(&lisp.ctx, stream).is_err());
    }
}

#[test]
fn line_position_rejects_a_string_output_with_missing_storage() {
    let mut lisp = Lisp::new();
    let stream = lisp.raw_stream(&[Word::fixnum(-2), Word::fixnum(0)]);
    let stream = Stream::from_word(lisp.get(stream));
    assert!(
        ncl_lib_streams::character::known_output_line_start(&mut lisp.ctx, &lisp.runtime, stream,)
            .is_err()
    );
}

#[test]
fn file_string_length_rejects_a_malformed_character_without_writing() {
    let mut lisp = Lisp::new();
    let stream = lisp.output();
    let text = lisp.string("abc");
    let word = lisp.get(text);
    lisp.ctx
        .write_object_slot(word, ncl_object::string_offset::DATA, Word::fixnum(1))
        .unwrap();
    lisp.rejects("FILE-STRING-LENGTH", &[stream, text]);
    let word = lisp.get(text);
    lisp.ctx
        .write_object_slot(word, ncl_object::string_offset::DATA, character('a'))
        .unwrap();
    assert_eq!(
        lisp.apply("FILE-STRING-LENGTH", &[stream, text]),
        Word::fixnum(3)
    );
    assert_eq!(lisp.written(stream), "");
}

#[test]
fn malformed_standard_input_buffer_is_rejected_without_reading_the_terminal() {
    let mut lisp = Lisp::new();
    let zero = Word::fixnum(0);
    let cases = [
        [zero, Word::fixnum(9), zero],
        [zero, character('é'), Word::fixnum(99)],
        [zero, character('a'), Word::NIL],
        [Word::NIL, character('a'), zero],
    ];
    for [position, pending, offset] in cases {
        for name in ["READ-CHAR", "READ-BYTE", "CLEAR-INPUT"] {
            let stream = lisp.raw_stream(&[Word::fixnum(-6), position, pending, offset]);
            lisp.rejects(name, &[stream]);
        }
    }
}

#[test]
fn malformed_input_states_are_refused() {
    const DATA: i64 = 0;
    const STRING_INPUT: i64 = -1;
    const FILE_IO: i64 = -5;

    let mut lisp = Lisp::new();
    let nil = lisp.word(Word::NIL);
    let letter = lisp.word(character('a'));
    let zero = Word::fixnum(0);
    for (kind, fields) in [
        (DATA, &[][..]),
        (DATA, &[Word::NIL]),
        (DATA, &[zero, Word::NIL]),
        (DATA, &[zero, Word::fixnum(-1)]),
        (STRING_INPUT, &[]),
        (STRING_INPUT, &[Word::NIL]),
        (STRING_INPUT, &[zero]),
        (STRING_INPUT, &[zero, Word::NIL]),
        (FILE_IO, &[]),
        (FILE_IO, &[Word::NIL]),
        (FILE_IO, &[zero]),
        (FILE_IO, &[zero, Word::fixnum(3)]),
    ] {
        let mut state = vec![Word::fixnum(kind)];
        state.extend_from_slice(fields);
        let stream = lisp.raw_stream(&state);
        for name in ["READ-CHAR", "READ-LINE", "READ-BYTE"] {
            lisp.rejects(name, &[stream]);
        }
        lisp.rejects("PEEK-CHAR", &[nil, stream]);
        lisp.rejects("UNREAD-CHAR", &[letter, stream]);
    }
    let text = lisp.string("a");
    let text = lisp.get(text);
    let unbounded = lisp.raw_stream(&[Word::fixnum(STRING_INPUT), zero, text, Word::NIL]);
    lisp.rejects("READ-CHAR", &[unbounded]);
}
