use crate::load::keyword_name;
use crate::{Runtime, RuntimeError};
use ncl_compiler_front::{EvalSituation, FrontError, SymbolRef};
use ncl_object::{ObjectRef, Word, classify_object};

/// How a top-level form is processed (CLHS 3.2.3.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopLevelMode {
    /// Evaluate, as `eval` and `load` of a source file do.
    Execute,
    /// Evaluate what `compile-file` left for load time.
    LoadFasl,
    /// Compile, and also evaluate when `compile_time_too` is set.
    CompileFile { compile_time_too: bool },
}

impl TopLevelMode {
    /// Whether an ordinary form is compiled without being evaluated.
    pub fn compiles_only(self) -> bool {
        self == Self::CompileFile {
            compile_time_too: false,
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
            TopLevelMode::Execute => {
                if self.execute {
                    Some(mode)
                } else {
                    None
                }
            }
            TopLevelMode::LoadFasl => {
                if self.load {
                    Some(mode)
                } else {
                    None
                }
            }
            TopLevelMode::CompileFile { compile_time_too } => {
                let evaluates = self.compile || (self.execute && compile_time_too);
                match (self.load, evaluates) {
                    (true, compile_time_too) => {
                        Some(TopLevelMode::CompileFile { compile_time_too })
                    }
                    (false, true) => Some(TopLevelMode::Execute),
                    (false, false) => None,
                }
            }
        }
    }
}

/// The mode for the body of the `eval-when` form with these `arguments`, or
/// `None` when the body is discarded.
pub fn eval_when_mode(
    runtime: &mut Runtime,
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
    let mut situations = Situations::default();
    for word in words {
        let situation = situation(runtime, word)?;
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

fn situation(runtime: &Runtime, word: Word) -> Result<EvalSituation, RuntimeError> {
    let Some(name) = keyword_name(&runtime.context, &runtime.object, word)? else {
        return Err(malformed("eval-when situations must be keywords"));
    };
    [
        ("COMPILE-TOPLEVEL", EvalSituation::CompileToplevel),
        ("LOAD-TOPLEVEL", EvalSituation::LoadToplevel),
        ("EXECUTE", EvalSituation::Execute),
        ("EVAL", EvalSituation::Eval),
    ]
    .into_iter()
    .find(|(known, _)| *known == name)
    .map(|(_, situation)| situation)
    .ok_or_else(|| malformed(&format!("unknown eval-when situation :{name}")))
}

fn malformed(detail: &str) -> RuntimeError {
    RuntimeError::Front(FrontError::MalformedForm {
        operator: SymbolRef::interned("COMMON-LISP", "EVAL-WHEN"),
        detail: detail.to_owned(),
    })
}
