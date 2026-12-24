//! The conditions the reader builtins leave for their caller.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    HeapRootedWord, LispError, ObjectError, ObjectRef, Runtime, ThreadContext, Word, car, cdr,
    classify_object, make_cons,
};

use crate::support::Lisp;

/// The stream of the pending `READER-ERROR` or `END-OF-FILE`, and which it is.
fn pending_stream(lisp: &mut Lisp) -> (&'static str, HeapRootedWord) {
    match lisp.ctx.take_pending_lisp_error() {
        Some(LispError::Condition(ConditionErrorData::ReaderError { stream })) => {
            ("READER-ERROR", lisp.root(stream))
        }
        Some(LispError::Condition(ConditionErrorData::EndOfFile { stream })) => {
            ("END-OF-FILE", lisp.root(stream))
        }
        other => panic!("unexpected pending condition: {other:?}"),
    }
}

const FAILURES: &[(&str, &str)] = &[
    (")", "READER-ERROR"),
    ("#z", "READER-ERROR"),
    ("1/0", "READER-ERROR"),
    ("(a b", "END-OF-FILE"),
    ("\"a", "END-OF-FILE"),
    ("", "END-OF-FILE"),
];

#[test]
fn a_stream_reading_error_carries_the_stream() {
    let mut lisp = Lisp::new();
    for name in ["READ", "READ-PRESERVING-WHITESPACE"] {
        for (text, condition) in FAILURES {
            let string = lisp.string(text);
            let stream = lisp
                .call("COMMON-LISP", "MAKE-STRING-INPUT-STREAM", &[&string])
                .unwrap();
            let error = lisp.call("COMMON-LISP", name, &[&stream]).err();
            assert_eq!(error, Some(ObjectError::TypeError), "{name} {text:?}");
            let (found, reported) = pending_stream(&mut lisp);
            assert_eq!(found, *condition, "{name} {text:?}");
            assert_eq!(reported.get(), stream.get(), "{name} {text:?}");
        }
    }
}

#[test]
fn a_delimited_list_error_carries_the_stream() {
    let mut lisp = Lisp::new();
    let string = lisp.string("1 #z");
    let stream = lisp
        .call("COMMON-LISP", "MAKE-STRING-INPUT-STREAM", &[&string])
        .unwrap();
    let closer = lisp.root(Word::character(u32::from(']')));
    let result = lisp.call("COMMON-LISP", "READ-DELIMITED-LIST", &[&closer, &stream]);
    assert_eq!(result.err(), Some(ObjectError::TypeError));
    let (found, reported) = pending_stream(&mut lisp);
    assert_eq!(found, "READER-ERROR");
    assert_eq!(reported.get(), stream.get());
}

#[test]
fn a_string_reading_error_carries_a_string_stream() {
    let mut lisp = Lisp::new();
    for (text, condition) in FAILURES {
        let string = lisp.string(text);
        let error = lisp
            .call("COMMON-LISP", "READ-FROM-STRING", &[&string])
            .err();
        assert_eq!(error, Some(ObjectError::TypeError), "{text:?}");
        let (found, reported) = pending_stream(&mut lisp);
        assert_eq!(found, *condition, "{text:?}");
        let kind = classify_object(&lisp.ctx, reported.get());
        assert!(matches!(kind, ObjectRef::Stream(_)), "{text:?}: {kind:?}");
    }
}

#[test]
fn a_string_reading_error_has_no_stream_without_the_streams_library() {
    let mut lisp = Lisp::without_streams();
    for (text, condition) in FAILURES {
        let string = lisp.string(text);
        let error = lisp
            .call("COMMON-LISP", "READ-FROM-STRING", &[&string])
            .err();
        assert_eq!(error, Some(ObjectError::TypeError), "{text:?}");
        let (found, reported) = pending_stream(&mut lisp);
        assert_eq!(found, *condition, "{text:?}");
        assert_eq!(reported.get(), Word::NIL, "{text:?}");
    }
}

/// Convert a `TYPE-ERROR` to the cons of its datum and expected type.
fn type_error_cons(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    let LispError::Condition(ConditionErrorData::TypeError {
        datum,
        expected_type,
    }) = error
    else {
        return Err(ObjectError::Layout);
    };
    make_cons(ctx, runtime, datum, expected_type)
}

#[test]
fn an_unknown_readtable_case_is_a_type_error_naming_the_modes() {
    let mut lisp = Lisp::new();
    lisp.runtime.register_lisp_error_converter(type_error_cons);
    let table = lisp.call("COMMON-LISP", "COPY-READTABLE", &[]).unwrap();
    for (package, name) in [("KEYWORD", "SIDEWAYS"), ("COMMON-LISP-USER", "UPCASE")] {
        let mode = lisp.symbol(package, name);
        let error = lisp
            .call("NCL-EXT", "READTABLE-CASE-SET", &[&table, &mode])
            .err();
        assert_eq!(error, Some(ObjectError::TypeError));
        let condition = lisp.ctx.take_pending_condition().unwrap();
        assert_eq!(car(&lisp.ctx, condition), Ok(mode.get()));
        assert_eq!(
            lisp.show(cdr(&lisp.ctx, condition).unwrap()),
            "(MEMBER UPCASE DOWNCASE PRESERVE INVERT)"
        );
    }
    let mode = lisp.symbol("KEYWORD", "INVERT");
    let stored = lisp.call("NCL-EXT", "READTABLE-CASE-SET", &[&table, &mode]);
    assert_eq!(stored.unwrap().get(), mode.get());
}
