//! The message of every front-end failure, and the object error behind one.

use std::error::Error as _;

use ncl_compiler_front::{FrontError, SymbolRef};
use ncl_object::ObjectError;

#[test]
fn every_failure_says_what_was_wrong() {
    let symbol = || SymbolRef::interned("COMMON-LISP-USER", "X");
    let cases = [
        (FrontError::ImproperList, "improper list"),
        (
            FrontError::WrongNumberOfForms {
                operator: symbol(),
                expected: "one form",
                found: 2,
            },
            "expects one form, found 2 subforms",
        ),
        (
            FrontError::LambdaListOrder { keyword: symbol() },
            "out of order",
        ),
        (
            FrontError::DuplicateLambdaListKeyword { keyword: symbol() },
            "more than once",
        ),
        (
            FrontError::UnknownLambdaListKeyword { keyword: symbol() },
            "unknown lambda list keyword",
        ),
        (
            FrontError::DuplicateName { name: symbol() },
            "duplicate name",
        ),
        (
            FrontError::MalformedDeclaration {
                detail: "d".to_owned(),
            },
            "malformed declaration: d",
        ),
        (FrontError::UnsupportedLiteral, "literal set"),
        (FrontError::DeletedPackageLiteral, "package"),
        (
            FrontError::MacroExpansion {
                name: symbol(),
                detail: "d".to_owned(),
            },
            "failed: d",
        ),
        (
            FrontError::InvalidOperator {
                detail: "d".to_owned(),
            },
            "invalid operator: d",
        ),
        (
            FrontError::MalformedForm {
                operator: symbol(),
                detail: "d".to_owned(),
            },
            "form: d",
        ),
        (
            FrontError::NoRepresentation { operator: symbol() },
            "no AST representation",
        ),
        (
            FrontError::Object(ObjectError::TypeError),
            "object layer error",
        ),
    ];
    for (error, expected) in cases {
        let message = error.to_string();
        assert!(message.contains(expected), "{error:?}: {message}");
        assert_eq!(
            error.source().is_some(),
            matches!(error, FrontError::Object(_)),
            "{error:?}"
        );
    }
}
