use crate::{Evaluation, RuntimeError};
use ncl_compiler_front::form::{UninternedTable, symbol_ref};
use ncl_compiler_front::{EvalSituation, FrontError, SymbolRef};
use ncl_object::{ObjectRef, Word, classify_object};

/// How a top-level form is processed (CLHS 3.2.3.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopLevelMode {
    /// Evaluate, as `eval` and `load` of a source file do.
    Execute,
    /// Evaluate what `compile-file` left for load time. `compile_time_too` is
    /// the setting that `compile-file` had for the same form.
    LoadFasl { compile_time_too: bool },
    /// Evaluate only the definitions of a body that `compile-file` evaluated and
    /// did not leave for load time. A FASL load compiles the later forms again,
    /// so they need the definitions again.
    LoadDefinitions,
    /// Compile, and also evaluate when `compile_time_too` is set.
    CompileFile { compile_time_too: bool },
}

/// What a mode does with a form that is not a definition it needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrdinaryForm {
    /// Compile and run it.
    Evaluate,
    /// Compile and run a form from a FASL, deferring macro errors.
    EvaluateFasl,
    /// Compile it without running it.
    Compile,
    /// Leave it alone.
    Skip,
}

impl TopLevelMode {
    /// What becomes of an ordinary form.
    pub const fn ordinary_form(self) -> OrdinaryForm {
        match self {
            Self::LoadFasl { .. } => OrdinaryForm::EvaluateFasl,
            Self::Execute
            | Self::CompileFile {
                compile_time_too: true,
            } => OrdinaryForm::Evaluate,
            Self::CompileFile {
                compile_time_too: false,
            } => OrdinaryForm::Compile,
            Self::LoadDefinitions => OrdinaryForm::Skip,
        }
    }
}

/// The situations that an `eval-when` form names.
#[derive(Clone, Copy, Debug, Default)]
struct Situations {
    compile: bool,
    load: bool,
    execute: bool,
}

impl Situations {
    /// The mode for the body, or `None` when the body is discarded (CLHS Figure
    /// 3-7).
    const fn body_mode(self, mode: TopLevelMode) -> Option<TopLevelMode> {
        match mode {
            TopLevelMode::Execute | TopLevelMode::LoadDefinitions => {
                if self.execute {
                    Some(mode)
                } else {
                    None
                }
            }
            TopLevelMode::LoadFasl { compile_time_too } => {
                match (self.load, self.compiler_evaluates(compile_time_too)) {
                    (true, compile_time_too) => Some(TopLevelMode::LoadFasl { compile_time_too }),
                    (false, true) => Some(TopLevelMode::LoadDefinitions),
                    (false, false) => None,
                }
            }
            TopLevelMode::CompileFile { compile_time_too } => {
                match (self.load, self.compiler_evaluates(compile_time_too)) {
                    (true, compile_time_too) => {
                        Some(TopLevelMode::CompileFile { compile_time_too })
                    }
                    (false, true) => Some(TopLevelMode::Execute),
                    (false, false) => None,
                }
            }
        }
    }

    /// Whether `compile-file` evaluates the body.
    const fn compiler_evaluates(self, compile_time_too: bool) -> bool {
        self.compile || (self.execute && compile_time_too)
    }
}

/// The mode for the body of the `eval-when` form with these `arguments`, or
/// `None` when the body is discarded.
pub fn eval_when_mode(
    runtime: &mut Evaluation<'_>,
    arguments: &[Word],
    mode: TopLevelMode,
) -> Result<Option<TopLevelMode>, RuntimeError> {
    let Some(first) = arguments.first() else {
        return Err(malformed("missing situations"));
    };
    let words = if *first == Word::NIL {
        Vec::new()
    } else if matches!(
        classify_object(&runtime.context, *first),
        ObjectRef::Cons(_)
    ) {
        ncl_compiler_front::form::list(&mut runtime.context, *first)?
    } else {
        vec![*first]
    };
    let mut uninterned = UninternedTable::new(&mut runtime.context);
    let mut situations = Situations::default();
    for word in words {
        let situation = situation(runtime, &mut uninterned, word)?;
        if situation == EvalSituation::CompileToplevel {
            situations.compile = true;
        } else if situation == EvalSituation::LoadToplevel {
            situations.load = true;
        } else {
            situations.execute = true;
        }
    }
    Ok(situations.body_mode(mode))
}

fn situation(
    runtime: &mut Evaluation<'_>,
    uninterned: &mut UninternedTable,
    word: Word,
) -> Result<EvalSituation, RuntimeError> {
    if !matches!(
        classify_object(&runtime.context, word),
        ObjectRef::Symbol(_)
    ) {
        return Err(malformed(
            "eval-when situations must be keywords, COMPILE, LOAD, or EVAL",
        ));
    }
    let name = symbol_ref(&mut runtime.context, uninterned, word)?;
    EvalSituation::from_symbol(&name)
        .ok_or_else(|| malformed(&format!("unknown eval-when situation {name}")))
}

fn malformed(detail: &str) -> RuntimeError {
    RuntimeError::Front(FrontError::MalformedForm {
        operator: SymbolRef::interned("COMMON-LISP", "EVAL-WHEN"),
        detail: detail.to_owned(),
    })
}
