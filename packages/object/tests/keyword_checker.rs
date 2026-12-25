//! Integration tests for the keyword-argument checker behind compiled entries.

use ncl_object::package::Package;
use ncl_object::{
    FunctionObject, LispError, ObjectError, ProgramError, Runtime, ThreadContext, Word, make_cons,
};

const UNKNOWN_KEYWORD: Option<LispError> =
    Some(LispError::ProgramError(ProgramError::UnknownKeyword));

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

    /// Check `arguments` as compiled code does, and return the recorded error.
    fn check(
        &mut self,
        arguments: &[Word],
        allow_other_keys: Word,
        allowed: &[Word],
    ) -> Result<Option<LispError>, ObjectError> {
        let arguments = self.list(arguments)?;
        let allowed = self.list(allowed)?;
        let result = self.runtime.call_builtin_from_generated_code(
            &mut self.ctx,
            self.function,
            &[arguments, allow_other_keys, allowed],
        );
        let recorded = self.ctx.take_pending_lisp_error();
        match (result, recorded) {
            (Ok(_), None) => Ok(None),
            (Err(ObjectError::TypeError), Some(error)) => Ok(Some(error)),
            (Err(error), _) => Err(error),
            (Ok(_), Some(error)) => panic!("accepted call recorded {error:?}"),
        }
    }
}

#[test]
fn an_empty_allowed_list_accepts_no_indicator() -> Result<(), ObjectError> {
    let mut checker = Checker::new()?;
    let one = Word::fixnum(1);
    let unknown = checker.keyword("UNKNOWN")?;
    let allow = checker.keyword("ALLOW-OTHER-KEYS")?;

    assert_eq!(checker.check(&[], Word::NIL, &[])?, None);
    assert_eq!(checker.check(&[allow, Word::NIL], Word::NIL, &[])?, None);
    for indicator in [Word::NIL, unknown] {
        assert_eq!(
            checker.check(&[indicator, one], Word::NIL, &[])?,
            UNKNOWN_KEYWORD
        );
        assert_eq!(checker.check(&[indicator, one], Word::TRUE, &[])?, None);
        assert_eq!(
            checker.check(&[indicator, one], Word::NIL, &[indicator])?,
            None
        );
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
        (Word::NIL, Word::TRUE, UNKNOWN_KEYWORD),
        (Word::TRUE, Word::NIL, None),
    ] {
        for arguments in [
            [allow, first, allow, second, unknown, one],
            [unknown, one, allow, first, allow, second],
            [allow, first, unknown, one, allow, second],
        ] {
            assert_eq!(checker.check(&arguments, Word::NIL, &[])?, expected);
        }
    }
    Ok(())
}
