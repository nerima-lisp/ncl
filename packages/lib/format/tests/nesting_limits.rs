//! FORMAT nesting boundaries.
#![expect(clippy::unwrap_used, reason = "test fixtures")]

use ncl_lib_format::{ParseErrorKind, parse};
use ncl_object::{
    FunctionObject, ObjectError, Runtime, StorageCondition, ThreadContext, Word, make_string,
};

#[test]
fn nested_and_mixed_directives_stop_at_the_limit() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            for mixed in [false, true] {
                let control = |depth: usize| {
                    let mut text = String::new();
                    let mut closing = Vec::new();
                    for i in 0..depth {
                        if mixed && i % 2 == 0 {
                            text.push_str("~[");
                            closing.push("~]");
                        } else {
                            text.push_str("~{");
                            closing.push("~}");
                        }
                    }
                    for close in closing.iter().rev() {
                        text.push_str(close);
                    }
                    text
                };
                assert!(parse(&control(64)).is_ok());
                let mut malformed = control(64);
                malformed.truncate(malformed.len() - 2);
                assert!(parse(&malformed).is_err());
                assert_eq!(
                    parse(&control(65)).unwrap_err().kind,
                    ParseErrorKind::NestingLimit
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn registered_format_reports_storage_exhaustion() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_streams::register_with_context(&runtime, &mut ctx).unwrap();
    ncl_lib_format::register(&runtime, &mut ctx).unwrap();
    let function =
        FunctionObject::try_from(runtime.function(&mut ctx, "COMMON-LISP", "FORMAT").unwrap())
            .unwrap();
    let control = format!("{}{}", "~{".repeat(65), "~}".repeat(65));
    let control = make_string(&mut ctx, &runtime, &control.chars().collect::<Vec<_>>()).unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::NIL, control]),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
}
