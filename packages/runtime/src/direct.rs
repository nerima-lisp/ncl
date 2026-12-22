//! Running simple top-level forms without compiling them.
//!
//! A `load`ed form that is only a call of a global function on constants and
//! further such calls is evaluated by calling those functions' entries, the same
//! entries compiled code would call. Every other form is compiled.
use std::collections::HashMap;
use std::rc::Rc;

use ncl_compiler_front::ast::{Expr, Operator};
use ncl_compiler_front::{
    Literal, NumberLiteral, SymbolRef, lower_literal_constants, lower_toplevel_for_eval,
};
use ncl_object::{
    Function, FunctionObject, HeapRootedWord, ObjectError, Word, function_code, function_entry,
    symbol_function, symbol_is_macro,
};

use crate::{Runtime, RuntimeError};

/// Operators the compiler may open-code instead of calling the global function.
const OPEN_CODED: [&str; 13] = [
    "+",
    "*",
    "-",
    "<",
    "1+",
    "1-",
    "CAR",
    "CDR",
    "CONS",
    "FUNCALL",
    "SYMBOL-VALUE",
    "symbol-value",
    "set-symbol-value",
];

/// Fewest argument slots a direct call provides. A function does not check its
/// argument count, so it reads a slot for each required parameter it has.
const ARGUMENT_SLOTS: usize = 16;

/// Objects that the pieces of one expansion have to share to keep identity.
#[derive(Default)]
pub struct SharedLiterals {
    pub uninterned_symbols: HashMap<u32, HeapRootedWord>,
    pub literal_objects: HashMap<u32, HeapRootedWord>,
}

impl Runtime {
    /// Evaluate a form read by `load`, directly when it is simple enough.
    pub(crate) fn load_form(&mut self, form: Word) -> Result<Word, RuntimeError> {
        // A custom pass runner observes compilation, so compile everything.
        if self.pass_runner.is_some() {
            return self.eval_form(form);
        }
        let expr = self.expand_form(form)?;
        self.evaluate_expr(&expr, &mut SharedLiterals::default())
            .map(|(value, _)| value)
    }

    fn evaluate_expr(
        &mut self,
        expr: &Expr,
        literals: &mut SharedLiterals,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        if let Some((name, arguments)) = self.direct_call(expr, literals) {
            return self.call_directly(name, arguments, literals);
        }
        match expr {
            Expr::Progn(forms) if self.has_direct_part(expr, literals) => {
                // A child that cannot be lowered has to fail before an earlier
                // child runs, as it does when the whole form is compiled.
                lower_toplevel_for_eval(expr)?;
                self.evaluate_progn(forms, literals)
            }
            // check-added-lines: allow(wildcard) every other expression is compiled.
            _ => self.compile_expr(expr, literals),
        }
    }

    /// Evaluate the children of a `progn` in order. Each run of children that
    /// cannot be evaluated directly is compiled as one `progn`.
    fn evaluate_progn(
        &mut self,
        forms: &[Expr],
        literals: &mut SharedLiterals,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let mut result = (Word::NIL, vec![Word::NIL]);
        let mut rest = forms;
        while let Some((first, tail)) = rest.split_first() {
            if self.has_direct_part(first, literals) {
                result = self.evaluate_expr(first, literals)?;
                rest = tail;
                continue;
            }
            let length = 1 + tail
                .iter()
                .take_while(|form| !self.has_direct_part(form, literals))
                .count();
            let (run, after) = rest.split_at(length);
            result = match run {
                [form] => self.compile_expr(form, literals)?,
                // check-added-lines: allow(wildcard) longer runs stay together.
                _ => self.compile_expr(&Expr::Progn(run.to_vec()), literals)?,
            };
            rest = after;
        }
        Ok(result)
    }

    /// Whether `expr` or a child of this `progn` can be evaluated directly.
    fn has_direct_part(&mut self, expr: &Expr, literals: &mut SharedLiterals) -> bool {
        match expr {
            Expr::Progn(forms) => forms
                .iter()
                .any(|form| self.has_direct_part(form, literals)),
            // check-added-lines: allow(wildcard) only a call can be direct.
            _ => self.direct_call(expr, literals).is_some(),
        }
    }

    /// The operator and arguments of a call that needs no compilation.
    fn direct_call<'a>(
        &mut self,
        expr: &'a Expr,
        literals: &mut SharedLiterals,
    ) -> Option<(&'a SymbolRef, &'a [Expr])> {
        let Expr::Call {
            operator: Operator::Name(name) | Operator::GlobalName(name),
            arguments,
        } = expr
        else {
            return None;
        };
        if OPEN_CODED.contains(&name.name.as_str()) {
            return None;
        }
        self.global_function(name, literals)?;
        for argument in arguments {
            match argument {
                Expr::Constant(
                    Literal::GlobalFunction(_)
                    | Literal::Number(NumberLiteral::SingleFloat(_) | NumberLiteral::DoubleFloat(_)),
                ) => return None,
                Expr::Constant(_) => {}
                // check-added-lines: allow(wildcard) anything else must be a direct call.
                _ => {
                    self.direct_call(argument, literals)?;
                }
            }
        }
        Some((name, arguments))
    }

    /// The function object a global, non-macro name is currently bound to.
    fn global_function(
        &mut self,
        name: &SymbolRef,
        literals: &mut SharedLiterals,
    ) -> Option<FunctionObject> {
        let symbol = self.operator_symbol(name, literals)?;
        if symbol_is_macro(&self.context, symbol).ok()? {
            return None;
        }
        self.function_cell(symbol)
    }

    fn operator_symbol(&mut self, name: &SymbolRef, literals: &mut SharedLiterals) -> Option<Word> {
        let constant = ncl_ir::Constant::Symbol {
            package: name.package.clone()?,
            name: name.name.clone(),
        };
        // A name that does not resolve is left for compilation to report.
        crate::constants::resolve_constant(
            &mut self.context,
            &self.object,
            &constant,
            &[],
            &mut literals.uninterned_symbols,
            &mut literals.literal_objects,
        )
        .ok()
    }

    fn function_cell(&self, symbol: Word) -> Option<FunctionObject> {
        FunctionObject::try_from(symbol_function(&self.context, symbol).ok()?).ok()
    }

    fn literal_value(
        &mut self,
        literal: &Literal,
        literals: &mut SharedLiterals,
    ) -> Result<Word, RuntimeError> {
        match literal {
            Literal::Nil => Ok(Word::NIL),
            Literal::T => Ok(Word::TRUE),
            // check-added-lines: allow(wildcard) the constant table resolves the rest.
            _ => {
                let function = lower_literal_constants(literal)?;
                let constants = self.make_constants(
                    &function,
                    &std::collections::BTreeMap::new(),
                    &mut literals.uninterned_symbols,
                    &mut literals.literal_objects,
                )?;
                let last = function
                    .constants
                    .len()
                    .checked_sub(1)
                    .ok_or(ObjectError::Layout)?;
                Ok(ncl_object::simple_vector_ref(
                    &self.context,
                    constants,
                    last,
                )?)
            }
        }
    }

    /// Evaluate the arguments left to right, then call the function's entry.
    fn call_directly(
        &mut self,
        name: &SymbolRef,
        arguments: &[Expr],
        literals: &mut SharedLiterals,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let mut roots = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let value = match argument {
                Expr::Constant(literal) => self.literal_value(literal, literals)?,
                // check-added-lines: allow(wildcard) `direct_call` admits only calls here.
                _ => self.evaluate_expr(argument, literals)?.0,
            };
            roots.push(HeapRootedWord::new(&self.context, value)?);
        }
        #[cfg(test)]
        {
            self.direct_calls += 1;
        }
        // The cell is read after the arguments, as compiled code reads it.
        let function = self
            .operator_symbol(name, literals)
            .and_then(|symbol| self.function_cell(symbol));
        let Some(function) = function else {
            // An argument removed the definition. A compiled call of the same
            // name signals the same condition.
            let call = Expr::Call {
                operator: Operator::Name(name.clone()),
                arguments: Vec::new(),
            };
            return self.compile_expr(&call, literals);
        };
        let function = function.as_word();
        let mut values = roots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
        let count = values.len();
        values.resize(count.max(ARGUMENT_SLOTS), Word::NIL);
        let object = Rc::clone(&self.object);
        ncl_object::with_heap_rooted_mut_slice(&object, &values, |arguments| {
            Ok(self.enter_function(function, arguments, count))
        })?
    }

    fn enter_function(
        &mut self,
        function: Word,
        arguments: &mut [Word],
        count: usize,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let designated = Function::from_word(function);
        let entry = function_entry(&self.context, designated)?;
        if entry == 0 {
            return Err(ObjectError::Layout.into());
        }
        let code_object = function_code(&self.context, designated)?;
        let mut registers = [0_u64; 4];
        for (register, argument) in registers.iter_mut().zip(arguments.iter()) {
            *register = argument.bits();
        }
        let count = i64::try_from(count).map_err(|_| ObjectError::Layout)?;
        let count = Word::fixnum(count).bits();
        let rest = arguments.get_mut(4..).ok_or(ObjectError::Layout)?;
        let rest = u64::try_from(rest.as_mut_ptr().addr()).map_err(|_| ObjectError::Layout)?;
        // Compiled code publishes one value before the call.
        self.context.set_multiple_value_area(&[Word::NIL])?;
        self.invoke_native(code_object, |context| {
            context.thread_access().invoke_entry_with_function_address(
                entry,
                function.bits(),
                count,
                registers,
                rest,
            )
        })
    }
}
