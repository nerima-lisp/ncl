//! Function and value special operators: `function`, `quote`, `the`,
//! `multiple-value-call`, `multiple-value-prog1`, `setq`, and the SBCL
//! extensions `%primitive`, `nlx-protect`, and `truly-the`.

use ncl_object::{HeapRootedWord, Word, car};

use crate::ast::{Expr, FunctionDesignator, Operator};
use crate::error::FrontError;
use crate::expand::FormExpander;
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
        if let Some(base) = setf_base(&datum) {
            let local = expander.setf_name(&base);
            if expander.env().lookup_function(&local) {
                return Ok(Expr::Function(FunctionDesignator::Name(local)));
            }
            return Ok(Expr::Call {
                operator: Operator::GlobalName(SymbolRef::interned("COMMON-LISP", "FDEFINITION")),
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

/// The `name` of a `(setf name)` function name.
pub(super) fn setf_base(datum: &Literal) -> Option<SymbolRef> {
    let parts = datum.list_elements()?;
    let [Literal::Symbol(operator), name] = parts.as_slice() else {
        return None;
    };
    if !operator.is_named("COMMON-LISP", "SETF") {
        return None;
    }
    if let Literal::Symbol(name) = name {
        return Some(name.clone());
    }
    let constant = if matches!(name, Literal::Nil) {
        "NIL"
    } else if matches!(name, Literal::T) {
        "T"
    } else {
        return None;
    };
    Some(SymbolRef::interned("COMMON-LISP", constant))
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
    Ok(Expr::Constant(expander.constant(argument.get())?))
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

/// Name the rejected assignment when `SETF` cannot expand the place a symbol
/// macro stands for, as when its expansion leads back to itself.
fn rejected_symbol_macro_assignment(error: FrontError) -> FrontError {
    match error {
        FrontError::MacroExpansion { name, detail }
            if name.is_common_lisp("SETF") && detail == "TypeError" =>
        {
            FrontError::MacroExpansion {
                name,
                detail: format!("a symbol macro expansion cannot be assigned: {detail}"),
            }
        }
        other => other,
    }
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
        let place = expander.symbol_macro_place(place)?;
        if place.get().is_cons() {
            if !pairs.is_empty() {
                forms.push(Expr::Setq(std::mem::take(&mut pairs)));
            }
            let assignment = expander
                .expand_place_assignment(&place, value)
                .map_err(rejected_symbol_macro_assignment)?;
            forms.push(assignment);
            continue;
        }
        let name = expander.variable(place.get())?;
        if expander.env().lookup_symbol_macro(&name).is_some() {
            return Err(FrontError::MalformedForm {
                operator: kind.symbol(),
                detail: format!("{name} is a symbol macro and cannot be assigned"),
            });
        }
        pairs.push((name, expander.expand(value.get())?));
    }
    if forms.is_empty() {
        return Ok(Expr::Setq(pairs));
    }
    if !pairs.is_empty() {
        forms.push(Expr::Setq(pairs));
    }
    Ok(Expr::Progn(forms))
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
