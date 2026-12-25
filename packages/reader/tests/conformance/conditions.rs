//! The conditions the reader builtins leave for their caller.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, HeapRootedWord, LispError, ObjectError, ObjectRef, Runtime, StorageCondition,
    ThreadContext, Word, car, cdr, classify_object, make_cons, make_specialized_array, put,
    specialized_array_offset,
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

/// Fail each allocation of a `READ-FROM-STRING` that ends in a reader error, one
/// at a time, and return how many there are and the stream finally reported.
fn fail_each_allocation(lisp: &mut Lisp) -> (usize, HeapRootedWord) {
    let string = lisp.string("#z");
    // The first call interns the symbols it uses.
    let error = lisp
        .call("COMMON-LISP", "READ-FROM-STRING", &[&string])
        .err();
    assert_eq!(error, Some(ObjectError::TypeError));
    assert_eq!(pending_stream(lisp).0, "READER-ERROR");
    for failures in 0..64 {
        lisp.ctx
            .thread_access()
            .set_fail_allocation_after_for_test(failures)
            .unwrap();
        let error = lisp
            .call("COMMON-LISP", "READ-FROM-STRING", &[&string])
            .err();
        lisp.ctx
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .unwrap();
        if error == Some(ObjectError::TypeError) {
            let (found, stream) = pending_stream(lisp);
            assert_eq!(found, "READER-ERROR");
            return (failures, stream);
        }
        assert_eq!(
            error,
            Some(ObjectError::Storage(StorageCondition::CapacityExceeded)),
            "allocation {failures}"
        );
        assert_eq!(
            lisp.ctx.take_pending_lisp_error(),
            None,
            "allocation {failures}"
        );
    }
    panic!("the reading error was never reported");
}

#[test]
fn a_string_reading_error_reports_each_failed_allocation() {
    let (reading, stream) = fail_each_allocation(&mut Lisp::without_streams());
    assert_eq!(stream.get(), Word::NIL);
    let mut lisp = Lisp::new();
    let (reading_and_reporting, stream) = fail_each_allocation(&mut lisp);
    let kind = classify_object(&lisp.ctx, stream.get());
    assert!(matches!(kind, ObjectRef::Stream(_)), "{kind:?}");
    // Reporting copies the text and then makes a string stream over the copy.
    assert!(
        reading_and_reporting > reading + 1,
        "{reading_and_reporting} allocations, {reading} without a stream"
    );
}

#[test]
fn a_character_vector_holding_another_object_is_not_read() {
    let mut lisp = Lisp::new();
    let digit = Word::character(u32::from('1'));
    let vector = make_specialized_array(
        &mut lisp.ctx,
        &lisp.runtime,
        ArrayElementType::Character,
        &[digit],
    )
    .unwrap();
    let vector = lisp.root(vector);
    let read = lisp.call("COMMON-LISP", "READ-FROM-STRING", &[&vector]);
    assert_eq!(read.unwrap().get(), Word::fixnum(1));
    let element = specialized_array_offset::DATA;
    put(&mut lisp.ctx, vector.get(), element, Word::NIL).unwrap();
    let read = lisp.call("COMMON-LISP", "READ-FROM-STRING", &[&vector]);
    assert_eq!(read.err(), Some(ObjectError::TypeError));
    assert_eq!(lisp.ctx.take_pending_lisp_error(), None);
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
