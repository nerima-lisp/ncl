//! Binding special operators: `let`, `let*`, `progv`, `flet`, `labels`,
//! `macrolet`, and `symbol-macrolet`.

use ncl_object::{HeapRootedWord, Word, symbol_is_constant, symbol_is_special};

use crate::ast::{Expr, LetBinding, LocalFunction, LocalMacro, SymbolMacro};
use crate::declaration::Declaration;
use crate::error::FrontError;
use crate::expand::{FormExpander, LambdaListKind, LocalKind};
use crate::special::function::setf_base;
use crate::special::{self, SpecialForm};
use crate::symbols::SymbolRef;

/// Parse one of the binding special operators.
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
        SpecialForm::Let | SpecialForm::LetStar => let_form(expander, kind, form),
        SpecialForm::Progv => progv(expander, kind, form),
        SpecialForm::Flet => local_functions(expander, kind, form, false),
        SpecialForm::Labels => local_functions(expander, kind, form, true),
        SpecialForm::Macrolet => macrolet(expander, kind, form),
        _ => symbol_macrolet(expander, kind, form),
    }
}

/// `(let binding* declaration* form*)` or `let*`.
fn let_form(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let sequential = kind == SpecialForm::LetStar;
    let arguments = special::arguments(expander, kind, form)?;
    let Some((bindings_word, body_forms)) = arguments.split_first() else {
        return Err(special::arity(kind, "a binding list", 0));
    };
    let specifications = expander.elements(bindings_word.get())?;
    expander.env_mut().push_scope();
    let mut bindings = Vec::with_capacity(specifications.len());
    // Bindings whose symbol is already proclaimed special (by `defvar`,
    // `defparameter`, `declaim`, or `proclaim`) before this `let`/`let*` is
    // expanded. These are collected here, at expand time, because only the
    // expander has access to the live symbol table; the lowering lane (which
    // has no such access) re-derives special-ness purely from the
    // declarations an `Expr::Let` carries, so a synthesized
    // `Declaration::Special` is how that fact crosses the boundary.
    let mut global_specials = Vec::new();
    let mark = expander.local_definition_mark();
    let mut parallel = Vec::new();
    for specification in specifications.iter() {
        let (variable, value) = binding(expander, kind, specification.get())?;
        let value = value
            .map(|value| expander.expand(value.get()))
            .transpose()?;
        let name = variable.name.clone();
        if variable.is_special {
            global_specials.push(name.clone());
        }
        if sequential {
            variable.bind(expander)?;
        } else {
            parallel.push(variable);
        }
        bindings.push(LetBinding { name, value });
    }
    for variable in parallel {
        variable.bind(expander)?;
    }
    let body = expander.expand_rooted_declared_body(body_forms)?;
    expander.apply_declarations(&body.declarations);
    expander.env_mut().pop_scope();
    expander.leave_local_definitions(mark);
    let mut declarations = body.declarations;
    if !global_specials.is_empty() {
        declarations.push(Declaration::Special(global_specials));
    }
    Ok(Expr::Let {
        sequential,
        bindings,
        declarations,
        body: body.forms,
    })
}

/// The variable of one `let` binding.
struct LetVariable {
    symbol: HeapRootedWord,
    name: SymbolRef,
    /// Whether the variable is globally proclaimed special.
    is_special: bool,
}

impl LetVariable {
    fn new(expander: &mut FormExpander<'_>, symbol: Word) -> Result<Self, FrontError> {
        let symbol = HeapRootedWord::new(expander.ctx(), symbol)?;
        let is_special = symbol_is_special(expander.ctx(), symbol.get()).unwrap_or(false);
        let name = expander.variable(symbol.get())?;
        Ok(Self {
            symbol,
            name,
            is_special,
        })
    }

    fn bind(&self, expander: &mut FormExpander<'_>) -> Result<(), FrontError> {
        expander.bind_local_variable(&self.symbol, &self.name, self.is_special)
    }
}

/// One `let` binding: a symbol, or a `(symbol [init])` list.
///
/// Returns the binding's variable and its rooted init form, if any.
fn binding(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    specification: Word,
) -> Result<(LetVariable, Option<HeapRootedWord>), FrontError> {
    if !specification.is_cons() {
        return Ok((LetVariable::new(expander, specification)?, None));
    }
    let elements = expander.elements(specification)?;
    let Some((name, rest)) = elements.split_first() else {
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "empty binding".to_owned(),
        });
    };
    if rest.len() > 1 {
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "a binding takes a name and at most one init form".to_owned(),
        });
    }
    let variable = LetVariable::new(expander, name.get())?;
    let init_form = rest
        .first()
        .map(|init| HeapRootedWord::new(expander.ctx(), init.get()))
        .transpose()?;
    Ok((variable, init_form))
}

/// `(progv symbols values form*)`.
fn progv(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let [symbols, values, body_forms @ ..] = arguments.as_slice() else {
        return Err(special::arity(kind, "symbols and values", arguments.len()));
    };
    let symbols = expander.expand(symbols.get())?;
    let values = expander.expand(values.get())?;
    let body = expander.expand_rooted_all(body_forms)?;
    Ok(Expr::Progv {
        symbols: Box::new(symbols),
        values: Box::new(values),
        body,
    })
}

/// `(flet definition* declaration* form*)`, or `labels`.
fn local_functions(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
    recursive: bool,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((definitions_word, body_forms)) = arguments.split_first() else {
        return Err(special::arity(kind, "a definition list", 0));
    };
    let definition_forms = expander.elements(definitions_word.get())?;
    expander.env_mut().push_scope();
    let mark = expander.local_definition_mark();
    if recursive {
        for definition in definition_forms.iter() {
            let name = definition_name(expander, kind, definition.get())?;
            expander.env_mut().bind_function(name);
            expander.define_local(LocalKind::Function, definition.get())?;
        }
    }
    let mut definitions = Vec::with_capacity(definition_forms.len());
    for definition in definition_forms.iter() {
        let (name, lambda) = local_function(expander, kind, definition.get())?;
        definitions.push(LocalFunction { name, lambda });
    }
    if !recursive {
        // The names of `flet` are not visible in its own definitions.
        for (definition, source) in definitions.iter().zip(definition_forms.iter()) {
            expander.env_mut().bind_function(definition.name.clone());
            expander.define_local(LocalKind::Function, source.get())?;
        }
    }
    let body = expander.expand_rooted_declared_body(body_forms)?;
    expander.apply_declarations(&body.declarations);
    expander.env_mut().pop_scope();
    expander.leave_local_definitions(mark);
    let declarations = body.declarations;
    let body = body.forms;
    Ok(if recursive {
        Expr::Labels {
            definitions,
            declarations,
            body,
        }
    } else {
        Expr::Flet {
            definitions,
            declarations,
            body,
        }
    })
}

/// `(macrolet definition* declaration* form*)`.
fn macrolet(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((definitions_word, body_forms)) = arguments.split_first() else {
        return Err(special::arity(kind, "a definition list", 0));
    };
    let mark = expander.local_definition_mark();
    let definitions = enter_macrolet(expander, kind, definitions_word.get())?;
    let body = expander.expand_rooted_declared_body(body_forms)?;
    expander.apply_declarations(&body.declarations);
    expander.env_mut().pop_scope();
    expander.leave_local_definitions(mark);
    Ok(Expr::Macrolet {
        definitions,
        declarations: body.declarations,
        body: body.forms,
    })
}

/// Open a scope holding the local macros of a `macrolet` definition list.
fn enter_macrolet(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    definitions: Word,
) -> Result<Vec<LocalMacro>, FrontError> {
    let definition_forms = expander.elements(definitions)?;
    let mut compiled = Vec::with_capacity(definition_forms.len());
    for definition in definition_forms.iter() {
        let elements = expander.elements(definition.get())?;
        let Some((name, rest)) = elements.split_first() else {
            return Err(FrontError::MalformedForm {
                operator: kind.symbol(),
                detail: "empty macrolet definition".to_owned(),
            });
        };
        let name = expander.symbol(name.get())?;
        if rest.is_empty() {
            return Err(special::arity(kind, "a macro lambda list", 0));
        }
        let function = expander.compile_local_macro(&name, definition.get())?;
        compiled.push((name, function));
    }
    // The macros of one `macrolet` are not visible in its own definitions.
    expander.env_mut().push_scope();
    let mut definitions = Vec::with_capacity(compiled.len());
    for ((name, function), source) in compiled.into_iter().zip(definition_forms.iter()) {
        expander.define_local_macro(name.clone(), source.get(), function)?;
        definitions.push(LocalMacro { name });
    }
    Ok(definitions)
}

/// `(symbol-macrolet definition* declaration* form*)`.
fn symbol_macrolet(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    form: Word,
) -> Result<Expr, FrontError> {
    let arguments = special::arguments(expander, kind, form)?;
    let Some((definitions_word, body_forms)) = arguments.split_first() else {
        return Err(special::arity(kind, "a definition list", 0));
    };
    let mark = expander.local_definition_mark();
    let outer_places = expander.symbol_macro_places.len();
    let definitions = enter_symbol_macrolet(expander, kind, definitions_word.get())?;
    let body = expander.expand_rooted_declared_body(body_forms)?;
    expander.apply_declarations(&body.declarations);
    expander.env_mut().pop_scope();
    expander.leave_local_definitions(mark);
    expander.symbol_macro_places.truncate(outer_places);
    let declared_special = body.declarations.iter().any(|declaration| {
        matches!(declaration, Declaration::Special(names)
            if definitions.iter().any(|definition| names.contains(&definition.name)))
    });
    if declared_special {
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "a symbol macro cannot be declared special".to_owned(),
        });
    }
    Ok(Expr::SymbolMacrolet {
        definitions,
        declarations: body.declarations,
        body: body.forms,
    })
}

/// Open a scope holding the symbol macros of a `symbol-macrolet` definition list.
fn enter_symbol_macrolet(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    definitions: Word,
) -> Result<Vec<SymbolMacro>, FrontError> {
    let definition_forms = expander.elements(definitions)?;
    let mut definitions = Vec::with_capacity(definition_forms.len());
    let mut sources = Vec::with_capacity(definition_forms.len());
    for definition in definition_forms.iter() {
        let elements = expander.elements(definition.get())?;
        let [name, expansion] = elements.as_slice() else {
            return Err(FrontError::MalformedForm {
                operator: kind.symbol(),
                detail: "a symbol macro takes a name and one expansion".to_owned(),
            });
        };
        if symbol_is_constant(expander.ctx(), name.get()).unwrap_or(false)
            || symbol_is_special(expander.ctx(), name.get()).unwrap_or(false)
        {
            return Err(FrontError::MalformedForm {
                operator: kind.symbol(),
                detail: "a symbol macro cannot name a constant or special variable".to_owned(),
            });
        }
        let name = expander.variable(name.get())?;
        let source = HeapRootedWord::new(expander.ctx(), expansion.get())?;
        // A local macro expander in the body compiles this expansion too.
        let expansion = expander.expand_by_value(source.get())?;
        definitions.push(SymbolMacro { name, expansion });
        sources.push(source);
    }
    expander.env_mut().push_scope();
    for ((definition, form), source) in definitions.iter().zip(definition_forms.iter()).zip(sources)
    {
        expander.env_mut().bind_symbol_macro(definition.clone());
        expander.define_local(LocalKind::SymbolMacro, form.get())?;
        expander
            .symbol_macro_places
            .push((definition.name.clone(), source));
    }
    Ok(definitions)
}

impl FormExpander<'_> {
    /// Bring the macros of an enclosing `macrolet` or `symbol-macrolet` into
    /// scope for [`Self::expand_top_level_macros`]. The scope stays open. Any
    /// other `operator` binds no macro and changes nothing.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a definition is malformed or cannot be
    /// compiled.
    pub fn enter_top_level_macros(
        &mut self,
        operator: &HeapRootedWord,
        definitions: &HeapRootedWord,
    ) -> Result<(), FrontError> {
        let kind = SpecialForm::from_symbol(&self.symbol(operator.get())?);
        if let Some(kind @ SpecialForm::Macrolet) = kind {
            enter_macrolet(self, kind, definitions.get())?;
        } else if let Some(kind @ SpecialForm::SymbolMacrolet) = kind {
            enter_symbol_macrolet(self, kind, definitions.get())?;
        }
        Ok(())
    }
}

/// The names a local function definition introduces.
struct LocalName {
    /// The name the function is bound under.
    function: SymbolRef,
    /// The name of the implicit block around its body.
    block: SymbolRef,
}

/// Read a local function name: a symbol or `(setf symbol)`.
fn local_name(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    name: Word,
) -> Result<LocalName, FrontError> {
    if matches!(
        crate::form::classify_form(expander.ctx(), name),
        ncl_object::ObjectRef::Symbol(_)
    ) {
        let function = expander.symbol(name)?;
        return Ok(LocalName {
            block: function.clone(),
            function,
        });
    }
    if name.is_cons()
        && let Some(block) = setf_base(&expander.datum(name)?)
    {
        return Ok(LocalName {
            function: expander.setf_name(&block),
            block,
        });
    }
    Err(FrontError::MalformedForm {
        operator: kind.symbol(),
        detail: "a local function name must be a symbol or (setf symbol)".to_owned(),
    })
}

/// The name of a local function definition.
fn definition_name(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    definition: Word,
) -> Result<SymbolRef, FrontError> {
    let elements = expander.elements(definition)?;
    let Some((name, _)) = elements.split_first() else {
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "empty local function definition".to_owned(),
        });
    };
    Ok(local_name(expander, kind, name.get())?.function)
}

/// One local function definition: a name and a lambda body.
fn local_function(
    expander: &mut FormExpander<'_>,
    kind: SpecialForm,
    definition: Word,
) -> Result<(SymbolRef, crate::ast::LambdaExpr), FrontError> {
    let elements = expander.elements(definition)?;
    let Some((name, rest)) = elements.split_first() else {
        return Err(FrontError::MalformedForm {
            operator: kind.symbol(),
            detail: "empty local function definition".to_owned(),
        });
    };
    let name = local_name(expander, kind, name.get())?;
    let Some((lambda_list_form, body_forms)) = rest.split_first() else {
        return Err(special::arity(kind, "a lambda list", 0));
    };
    let mut lambda = expander.expand_rooted_lambda_body(
        lambda_list_form,
        body_forms,
        LambdaListKind::Ordinary,
    )?;
    lambda.body = vec![Expr::Block {
        name: name.block,
        body: lambda.body,
    }];
    Ok((name.function, lambda))
}
