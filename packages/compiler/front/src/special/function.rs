//! Function and value special operators: `function`, `quote`, `the`,
//! `multiple-value-call`, `multiple-value-prog1`, `setq`, and the SBCL
//! extensions `%primitive`, `nlx-protect`, and `truly-the`.

use ncl_object::{HeapRootedWord, Word, car};

use crate::ast::{Expr, FunctionDesignator, Operator};
use crate::error::FrontError;
use crate::expand::{FormExpander, SYMBOL_MACRO_LIMIT};
use crate::literal::Literal;
use crate::special::{self, SpecialForm};
use crate::symbols::SymbolRef;
use crate::types::TypeSpecifier;

/// Parse one of the function and value special operators.
///
/// # Errors
///
/// Returns a [`FrontError`] describing the malformed form.
pub fn parse(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    match kind {
        SpecialForm::Function => function_form(expander, kind, form),
        SpecialForm::Quote => quote(expander, kind, form),
        SpecialForm::The | SpecialForm::TrulyThe => the(expander, kind, form),
        SpecialForm::MultipleValueCall => multiple_value_call(expander, kind, form),
        SpecialForm::MultipleValueProg1 => multiple_value_prog1(expander, kind, form),
        SpecialForm::Setq => setq(expander, kind, form),
        SpecialForm::NlxProtect => nlx_protect(expander, kind, form),
        _ => primitive(expander, kind, form),
    }
}

/// `(function name)` or `(function (lambda ...))`.
fn function_form(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let [argument] = arguments.as_slice() else {
        return Err(special::arity(
            kind,
            "one function designator",
            arguments.len(),
        ));
    };
    if argument.get().is_cons() {
        let head = car(expander.ctx(), argument.get())?;
        let head = HeapRootedWord::new(expander.ctx(), head)?;
        if expander.is_named(head.get(), "LAMBDA")? {
            let lambda = expander.expand_lambda(argument.get())?;
            return Ok(Expr::Function(FunctionDesignator::Lambda(Box::new(lambda))));
        }
        let datum = expander.datum(argument.get())?;
        if let Some(parts) = datum.list_elements()
            && let [Literal::Symbol(operator), name] = parts.as_slice()
            && operator.is_named("COMMON-LISP", "SETF")
            && matches!(name, Literal::Symbol(_) | Literal::Nil | Literal::T)
        {
            return Ok(Expr::Call {
                operator: Operator::GlobalName(crate::symbols::SymbolRef::interned(
                    "COMMON-LISP",
                    "FDEFINITION",
                )),
                arguments: vec![Expr::Constant(datum)],
            });
        }
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "a compound function name has no AST representation".to_owned(),
        });
    }
    let name = expander.symbol(argument.get())?;
    Ok(Expr::Function(FunctionDesignator::Name(name)))
}

/// `(quote datum)`.
fn quote(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let [argument] = arguments.as_slice() else {
        return Err(special::arity(kind, "one datum", arguments.len()));
    };
    Ok(Expr::Constant(expander.datum(argument.get())?))
}

/// `(the type form)`, and `(sb-ext:truly-the type form)`.
fn the(expander: &mut FormExpander<'_>, kind: SpecialForm, form: Word) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let [type_form, value] = arguments.as_slice() else {
        return Err(special::arity(kind, "a type and a form", arguments.len()));
    };
    let type_form = if type_form.get() == Word::TRUE {
        Literal::T
    } else {
        expander.datum(type_form.get())?
    };
    let type_specifier = TypeSpecifier::new(type_form);
    let value = expander.expand(value.get())?;
    Ok(Expr::The {
        type_specifier,
        value: Box::new(value),
    })
}

/// `(multiple-value-call function form*)`.
fn multiple_value_call(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((function, rest)) = arguments.split_first() else {
        return Err(special::arity(kind, "a function form", 0));
    };
    let function = expander.expand(function.get())?;
    let arguments = expander.expand_rooted_all(rest)?;
    Ok(Expr::MultipleValueCall {
        function: Box::new(function),
        arguments,
    })
}

/// `(multiple-value-prog1 first form*)`.
fn multiple_value_prog1(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((first, rest)) = arguments.split_first() else {
        return Err(special::arity(kind, "a first form", 0));
    };
    let first = expander.expand(first.get())?;
    let forms = expander.expand_rooted_all(rest)?;
    Ok(Expr::MultipleValueProg1 {
        first: Box::new(first),
        forms,
    })
}

/// `(setq place value*)`.
fn setq(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    if arguments.is_empty() || arguments.len() % 2 != 0 {
        return Err(special::arity(
            kind,
            "an even number of place and value forms",
            arguments.len(),
        ));
    }
    let mut forms = Vec::new();
    let mut pairs = Vec::with_capacity(arguments.len() / 2);
    for pair in arguments.as_slice().chunks(2) {
        let [place, value] = pair else {
            return Err(special::arity(kind, "an even number of forms", pair.len()));
        };
        let name = expander.symbol(place.get())?;
        let (target, expansion) = assignment_target(expander, name);
        match expansion {
            None => pairs.push((target, expander.expand(value.get())?)),
            Some(expansion) => {
                let assigned = if matches!(expansion, Expr::Constant(_)) {
                    None
                } else {
                    expander.expand_symbol_macro_assignment(&target, value.get())?
                };
                let Some(assigned) = assigned else {
                    return Err(FrontError::MalformedForm {
                        operator: kind.symbol(),
                        detail: format!("{target} is a symbol macro and cannot be assigned"),
                    });
                };
                if !pairs.is_empty() {
                    forms.push(Expr::Setq(std::mem::take(&mut pairs)));
                }
                forms.push(assigned);
            }
        }
    }
    if forms.is_empty() {
        return Ok(Expr::Setq(pairs));
    }
    if !pairs.is_empty() {
        forms.push(Expr::Setq(pairs));
    }
    Ok(Expr::Progn(forms))
}

/// Follow symbol macros that name another symbol, returning the name that is
/// finally assigned and its expansion when it is itself a symbol macro.
fn assignment_target(
    expander: &FormExpander<'_>,
    mut name: SymbolRef,
) -> (SymbolRef, Option<Expr>) {
    let lookup = |name: &SymbolRef| {
        expander
            .env()
            .lookup_symbol_macro(name)
            .map(|definition| definition.expansion.clone())
    };
    let mut expansion = lookup(&name);
    for _ in 0..SYMBOL_MACRO_LIMIT {
        let Some(Expr::Variable(inner)) = expansion else {
            break;
        };
        name = inner;
        expansion = lookup(&name);
    }
    (name, expansion)
}

/// `(sb-sys:nlx-protect protected cleanup*)`.
///
/// The front end approximates it as `unwind-protect`; the distinction between
/// a cleanup that runs on every exit and one that runs only on a non-local exit
/// is not represented in the frozen AST.
fn nlx_protect(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((protected, cleanup)) = arguments.split_first() else {
        return Err(special::arity(kind, "a protected form", 0));
    };
    let protected = expander.expand(protected.get())?;
    let cleanup = expander.expand_rooted_all(cleanup)?;
    Ok(Expr::UnwindProtect {
        protected: Box::new(protected),
        cleanup,
    })
}

/// `(sb-sys:%primitive name arg*)`.
///
/// The frozen AST has no node that distinguishes a runtime builtin call from an
/// ordinary call, so the form is reported as a gap rather than lowered to a
/// shape the lowering lane would misread.
fn primitive(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let _ = special::arguments(expander, kind, form)?;
    Err(FrontError::MalformedForm {
        operator: kind.symbol(),
        detail: "no AST representation for sb-sys:%primitive yet".to_owned(),
    })
}
