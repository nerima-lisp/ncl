//! Running simple top-level forms without compiling them.
//!
//! A `load`ed form that is only a call of a global function on constants and
//! further such calls is evaluated by calling those functions' entries, the same
//! entries compiled code would call. Every other form is compiled. As in
//! compiled code, every name and literal of the form is resolved, and every
//! compiled part is compiled, before any part runs.
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use ncl_compiler_front::ast::{Expr, Operator};
use ncl_compiler_front::{Literal, NumberLiteral, SymbolRef, lower_literal_constants};
use ncl_object::{
    Function, FunctionObject, HeapRootedWord, ObjectError, Word, function_code, function_entry,
    symbol_function, symbol_is_macro,
};

use crate::invoke::CompiledForm;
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

/// A form that is ready to run.
enum Step {
    Value(HeapRootedWord),
    Call {
        symbol: HeapRootedWord,
        /// The definition seen before the form ran.
        function: HeapRootedWord,
        arguments: Vec<Self>,
    },
    Progn(Vec<Self>),
    /// An index into the forms compiled while preparing.
    Compiled(usize),
}

impl Runtime {
    /// Evaluate a form read by `load`, directly when it is simple enough.
    pub(crate) fn load_form(&mut self, form: Word) -> Result<Word, RuntimeError> {
        // A custom pass runner observes compilation, so compile everything.
        if self.pass_runner.is_some() {
            return self.eval_form(form);
        }
        let expr = self.expand_form(form)?;
        let mut compiled = Vec::new();
        let result = self
            .prepare(&expr, &mut SharedLiterals::default(), &mut compiled)
            .and_then(|step| self.run_step(&step, &compiled));
        // Keep the code of forms an earlier failure left unrun, too: their
        // functions are already published.
        for form in compiled {
            self.keep_code(form);
        }
        result.map(|(value, _)| value)
    }

    fn prepare(
        &mut self,
        expr: &Expr,
        literals: &mut SharedLiterals,
        compiled: &mut Vec<CompiledForm>,
    ) -> Result<Step, RuntimeError> {
        if let Some((name, arguments)) = self.direct_call(expr, literals) {
            return self.prepare_call(name, arguments, literals, compiled);
        }
        match expr {
            Expr::Progn(forms) if self.has_direct_part(expr, literals) => {
                self.prepare_progn(forms, literals, compiled)
            }
            // check-added-lines: allow(wildcard) every other expression is compiled.
            _ => self.prepare_compiled(expr, literals, compiled),
        }
    }

    fn prepare_compiled(
        &mut self,
        expr: &Expr,
        literals: &mut SharedLiterals,
        compiled: &mut Vec<CompiledForm>,
    ) -> Result<Step, RuntimeError> {
        let index = compiled.len();
        compiled.push(self.compile_form(expr, literals)?);
        Ok(Step::Compiled(index))
    }

    fn prepare_call(
        &mut self,
        name: &SymbolRef,
        arguments: &[Expr],
        literals: &mut SharedLiterals,
        compiled: &mut Vec<CompiledForm>,
    ) -> Result<Step, RuntimeError> {
        let symbol = self
            .operator_symbol(name, literals)
            .ok_or(ObjectError::UndefinedFunction)?;
        let symbol = HeapRootedWord::new(&self.context, symbol)?;
        let function = self
            .function_cell(symbol.get())
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = HeapRootedWord::new(&self.context, function.as_word())?;
        let mut prepared = Vec::with_capacity(arguments.len());
        for argument in arguments {
            prepared.push(match argument {
                Expr::Constant(literal) => {
                    let value = self.literal_value(literal, literals)?;
                    Step::Value(HeapRootedWord::new(&self.context, value)?)
                }
                // check-added-lines: allow(wildcard) `direct_call` admits only calls here.
                _ => self.prepare(argument, literals, compiled)?,
            });
        }
        Ok(Step::Call {
            symbol,
            function,
            arguments: prepared,
        })
    }

    /// Prepare the children of a `progn`. Each run of children that cannot be
    /// evaluated directly is compiled as one `progn`.
    fn prepare_progn(
        &mut self,
        forms: &[Expr],
        literals: &mut SharedLiterals,
        compiled: &mut Vec<CompiledForm>,
    ) -> Result<Step, RuntimeError> {
        let mut steps = Vec::new();
        let mut rest = forms;
        while let Some((first, tail)) = rest.split_first() {
            if self.has_direct_part(first, literals) {
                steps.push(self.prepare(first, literals, compiled)?);
                rest = tail;
                continue;
            }
            let length = 1 + tail
                .iter()
                .take_while(|form| !self.has_direct_part(form, literals))
                .count();
            let (run, after) = rest.split_at(length);
            steps.push(match run {
                [form] => self.prepare_compiled(form, literals, compiled)?,
                // check-added-lines: allow(wildcard) longer runs stay together.
                _ => self.prepare_compiled(&Expr::Progn(run.to_vec()), literals, compiled)?,
            });
            rest = after;
        }
        Ok(Step::Progn(steps))
    }

    fn run_step(
        &mut self,
        step: &Step,
        compiled: &[CompiledForm],
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        match step {
            Step::Value(value) => Ok((value.get(), vec![value.get()])),
            Step::Call {
                symbol,
                function,
                arguments,
            } => self.call_directly(symbol, function, arguments, compiled),
            Step::Progn(steps) => {
                let mut result = (Word::NIL, vec![Word::NIL]);
                for step in steps {
                    result = self.run_step(step, compiled)?;
                }
                Ok(result)
            }
            Step::Compiled(index) => {
                self.run_compiled(compiled.get(*index).ok_or(ObjectError::Layout)?)
            }
        }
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
        symbol: &HeapRootedWord,
        former: &HeapRootedWord,
        arguments: &[Step],
        compiled: &[CompiledForm],
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let mut roots = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let value = self.run_step(argument, compiled)?.0;
            roots.push(HeapRootedWord::new(&self.context, value)?);
        }
        #[cfg(test)]
        {
            self.direct_calls += 1;
        }
        // The cell is read after the arguments, as compiled code reads it.
        let Some(function) = self.function_cell(symbol.get()) else {
            // An argument removed the definition.
            return self.call_undefined(symbol.get(), former.get());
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

    /// Signal what a compiled call of the unbound `symbol` signals. `former`
    /// supplies the code object the native context requires.
    fn call_undefined(
        &mut self,
        symbol: Word,
        former: Word,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let code_object = function_code(&self.context, Function::from_word(former))?;
        let thread = self.context.thread_access().as_non_null().as_ptr().addr();
        let thread = u64::try_from(thread).map_err(|_| ObjectError::Layout)?;
        self.context.set_multiple_value_area(&[Word::NIL])?;
        self.invoke_native(code_object, |_| {
            crate::builtin_trampoline::call_undefined(symbol.bits(), thread)
        })
    }

    fn enter_function(
        &mut self,
        function: Word,
        arguments: &[Cell<Word>],
        count: usize,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let designated = Function::from_word(function);
        let entry = function_entry(&self.context, designated)?;
        if entry == 0 {
            return Err(ObjectError::Layout.into());
        }
        let code_object = function_code(&self.context, designated)?;
        let mut registers = [0_u64; 4];
        for (register, argument) in registers.iter_mut().zip(arguments) {
            *register = argument.get().bits();
        }
        let count = i64::try_from(count).map_err(|_| ObjectError::Layout)?;
        let count = Word::fixnum(count).bits();
        let rest = arguments.get(4..).ok_or(ObjectError::Layout)?;
        let rest = u64::try_from(rest.as_ptr().addr()).map_err(|_| ObjectError::Layout)?;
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
