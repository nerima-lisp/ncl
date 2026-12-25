//! Integration tests for the keyword-argument checker behind compiled entries.

use ncl_object::package::Package;
use ncl_object::{
    FunctionObject, LispError, ObjectError, ProgramError, Runtime, ThreadContext, Word, make_cons,
};

const UNKNOWN_KEYWORD: Word = Word::fixnum(1);

fn convert_unknown_keyword(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    if error == LispError::ProgramError(ProgramError::UnknownKeyword) {
        Ok(UNKNOWN_KEYWORD)
    } else {
        Err(ObjectError::Unsupported)
    }
}

struct Checker {
    ctx: ThreadContext,
    runtime: Runtime,
    function: FunctionObject,
}

impl Checker {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        runtime.register_lisp_error_converter(convert_unknown_keyword);
        let function = runtime
            .function(&mut ctx, "NCL-EXT", "CHECK-KEYWORDS")
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::Layout)?;
        Ok(Self {
            ctx,
            runtime,
            function,
        })
    }

    fn keyword(&mut self, name: &str) -> Result<Word, ObjectError> {
        let package = self
            .runtime
            .find_package(&self.ctx, "KEYWORD")
            .ok_or(ObjectError::Layout)?;
        Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .map(|(word, _)| word)
    }

    fn list(&mut self, words: &[Word]) -> Result<Word, ObjectError> {
        words.iter().rev().try_fold(Word::NIL, |tail, word| {
            make_cons(&mut self.ctx, &self.runtime, *word, tail)
        })
    }

    /// Whether the checker accepts `arguments`; a refusal must be the unknown
    /// keyword program error.
    fn accepts(
        &mut self,
        arguments: &[Word],
        allow_other_keys: Word,
        allowed: &[Word],
    ) -> Result<bool, ObjectError> {
        let arguments = self.list(arguments)?;
        let allowed = self.list(allowed)?;
        let result = self.runtime.call_builtin(
            &mut self.ctx,
            self.function,
            &[arguments, allow_other_keys, allowed],
        );
        match (result, self.ctx.take_pending_condition()) {
            (Ok(_), None) => Ok(true),
            (Err(ObjectError::TypeError), Some(condition)) if condition == UNKNOWN_KEYWORD => {
                Ok(false)
            }
            (Err(error), _) => Err(error),
            (Ok(_), Some(_)) => Err(ObjectError::ControlError),
        }
    }
}

#[test]
fn an_empty_allowed_list_accepts_no_indicator() -> Result<(), ObjectError> {
    let mut checker = Checker::new()?;
    let one = Word::fixnum(1);
    let unknown = checker.keyword("UNKNOWN")?;
    let allow = checker.keyword("ALLOW-OTHER-KEYS")?;

    assert!(checker.accepts(&[], Word::NIL, &[])?);
    assert!(checker.accepts(&[allow, Word::NIL], Word::NIL, &[])?);
    for indicator in [Word::NIL, unknown] {
        let arguments = [indicator, one];
        assert!(!checker.accepts(&arguments, Word::NIL, &[])?);
        assert!(checker.accepts(&arguments, Word::TRUE, &[])?);
        assert!(checker.accepts(&arguments, Word::NIL, &[indicator])?);
    }
    Ok(())
}

#[test]
fn the_leftmost_allow_other_keys_decides() -> Result<(), ObjectError> {
    let mut checker = Checker::new()?;
    let one = Word::fixnum(1);
    let unknown = checker.keyword("UNKNOWN")?;
    let allow = checker.keyword("ALLOW-OTHER-KEYS")?;

    for (first, second, expected) in [
        (Word::NIL, Word::TRUE, false),
        (Word::TRUE, Word::NIL, true),
    ] {
        for arguments in [
            [allow, first, allow, second, unknown, one],
            [unknown, one, allow, first, allow, second],
            [allow, first, unknown, one, allow, second],
        ] {
            assert_eq!(checker.accepts(&arguments, Word::NIL, &[])?, expected);
        }
    }
    Ok(())
}
