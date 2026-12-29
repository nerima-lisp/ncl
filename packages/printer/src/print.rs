//! The printing driver and its public entry points.

use std::collections::HashSet;

use ncl_arrays::is_string;
use ncl_conditions::ReportFunction;
use ncl_object::{
    Bignum, Complex, DoubleFloat, HeapRootedWord, HeapRootedWords, Instance, ObjectError,
    ObjectRef, Ratio, Runtime, ThreadContext, Word, car, cdr, classify_object, instance_class,
    make_string, simple_vector_length, simple_vector_ref, slot_ref, structure_layout,
    structure_ref, symbol_name,
};

use crate::array::{bit_vector_length, string_characters};
use crate::builtins::{funcall, variable_value, with_specials};
use crate::circle::{CircleLabel, CircleState, labelable};
use crate::error::PrintError;
use crate::options::PrintOptions;
use crate::pretty::capture_output;
use crate::sink::{CharSink, StringSink};

/// The column at which the pretty printer starts a new line.
const DEFAULT_MARGIN: usize = 80;

/// The printer state for one [`write()`] call.
pub struct Printer<'a> {
    pub(crate) ctx: &'a mut ThreadContext,
    pub(crate) runtime: &'a Runtime,
    pub(crate) sink: &'a mut dyn CharSink,
    pub(crate) options: PrintOptions,
    pub(crate) depth: usize,
    pub(crate) column: usize,
    pub(crate) margin: usize,
    circle: Option<CircleState>,
    active: HashSet<usize>,
}

impl<'a> Printer<'a> {
    pub fn new(
        ctx: &'a mut ThreadContext,
        runtime: &'a Runtime,
        sink: &'a mut dyn CharSink,
        options: PrintOptions,
    ) -> Self {
        let options = options.effective();
        Self {
            ctx,
            runtime,
            sink,
            options,
            depth: crate::pretty::depth(),
            column: 0,
            margin: DEFAULT_MARGIN,
            circle: None,
            active: HashSet::new(),
        }
    }

    /// Enable `*print-circle*` labelling for this print operation.
    pub fn enable_circle(&mut self, object: Word) -> Result<(), PrintError> {
        self.circle = Some(CircleState::scan(
            self.ctx,
            self.runtime,
            object,
            &self.options,
        )?);
        Ok(())
    }

    pub fn write_char(&mut self, character: char) -> Result<(), PrintError> {
        if character == '\n' {
            self.column = 0;
        } else {
            self.column += 1;
        }
        self.sink.write_char(character)
    }

    pub fn write_str(&mut self, text: &str) -> Result<(), PrintError> {
        for character in text.chars() {
            if character == '\n' {
                self.column = 0;
            } else {
                self.column += 1;
            }
        }
        self.sink.write_str(text)
    }

    /// Write `count` spaces.
    pub fn write_spaces(&mut self, count: usize) -> Result<(), PrintError> {
        for _ in 0..count {
            self.write_char(' ')?;
        }
        Ok(())
    }

    /// Write the separator between two sequence elements.
    ///
    /// When `*print-pretty*` is on and the current column has reached the
    /// margin, the separator becomes a newline and an indent to `indent`.
    pub fn separator(&mut self, indent: usize) -> Result<(), PrintError> {
        if self.options.pretty() && self.column >= self.margin {
            self.write_char('\n')?;
            self.write_spaces(indent)
        } else {
            self.write_char(' ')
        }
    }

    /// Print one object, honoring `*print-level*` and `*print-circle*`.
    pub fn print(&mut self, object: Word) -> Result<(), PrintError> {
        self.ctx.check_control_stack()?;
        if object == Word::NIL || object == Word::TRUE {
            return self.print_symbol(object);
        }
        if self.level_reached() && self.has_components(object) {
            return self.write_char('#');
        }
        let mut tracked = false;
        if labelable(self.ctx, object) {
            let address = object.address();
            let action = self
                .circle
                .as_mut()
                .and_then(|circle| circle.enter(address));
            match action {
                Some(CircleLabel::Definition(label)) => {
                    self.write_str(&format!("#{label}="))?;
                }
                Some(CircleLabel::Reference(label)) => {
                    self.write_str(&format!("#{label}#"))?;
                    return Ok(());
                }
                None => {
                    if !self.active.insert(address) {
                        return Err(PrintError::Circularity);
                    }
                    tracked = true;
                }
            }
        }
        self.depth += 1;
        let result = self.print_inner(object);
        self.depth -= 1;
        if tracked {
            self.active.remove(&object.address());
        }
        result
    }

    /// Whether the current depth is at or past `*print-level*`.
    pub fn level_reached(&self) -> bool {
        self.options
            .level()
            .is_some_and(|level| self.depth >= level.get())
    }

    /// Whether `*print-level*` applies to `object`. Atoms and bit vectors print
    /// at any depth.
    fn has_components(&self, object: Word) -> bool {
        object.is_cons()
            || (matches!(
                classify_object(self.ctx, object),
                ObjectRef::Cons(_)
                    | ObjectRef::SimpleVector(_)
                    | ObjectRef::SpecializedArray(_)
                    | ObjectRef::Array(_)
                    | ObjectRef::Structure(_)
            ) && bit_vector_length(self.ctx, object).is_none()
                && !is_string(self.ctx, object))
    }

    /// Whether a list tail must be printed as a labelled or cyclic object
    /// rather than inlined into the current list walk.
    ///
    /// A tail that carries a `*print-circle*` label, or that is already being
    /// printed without `*print-circle*`, has to go through [`Self::print`] so
    /// the label or the cycle error is emitted.
    pub fn tail_is_shared(&self, object: Word) -> bool {
        let address = object.address();
        self.circle.as_ref().map_or_else(
            || self.active.contains(&address),
            |circle| circle.has_label(address),
        )
    }

    /// Read a symbol's name into Rust text.
    pub fn symbol_text(&self, symbol: Word) -> Result<String, PrintError> {
        self.string_text(symbol_name(&*self.ctx, symbol)?)
    }

    /// Read a string object into Rust text.
    pub fn string_text(&self, string: Word) -> Result<String, PrintError> {
        Ok(string_characters(&*self.ctx, string)?.into_iter().collect())
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "ObjectRef is non-exhaustive and the printer has an opaque fallback"
    )]
    fn print_inner(&mut self, object: Word) -> Result<(), PrintError> {
        // `classify_object` reads a widetag from the first payload word, which
        // a headerless cons does not have. Characters are detected through the
        // sys word API before the widetag path.
        if let Some(code) = character_code(object) {
            return self.print_character(code);
        }
        if object.is_cons() {
            return self.print_cons(object);
        }
        match classify_object(self.ctx, object) {
            ObjectRef::Fixnum(value) => self.print_fixnum(value),
            ObjectRef::Character(character) => self.print_character(character),
            ObjectRef::Symbol(symbol) => self.print_symbol(symbol),
            ObjectRef::Cons(list) => self.print_cons(list),
            ObjectRef::String(string) => self.print_string(string),
            ObjectRef::SimpleVector(vector) => self.print_simple_vector(vector),
            ObjectRef::SpecializedArray(string) | ObjectRef::Array(string)
                if is_string(self.ctx, string) =>
            {
                self.print_string(string)
            }
            ObjectRef::SpecializedArray(array) => self.print_specialized_array(array),
            ObjectRef::Array(array) => self.print_array(array),
            ObjectRef::Bignum(number) => self.print_bignum(Bignum::from_word(number)),
            ObjectRef::Ratio(number) => self.print_ratio(Ratio::from_word(number)),
            ObjectRef::DoubleFloat(number) => self.print_double(DoubleFloat::from_word(number)),
            ObjectRef::Complex(number) => self.print_complex(Complex::from_word(number)),
            ObjectRef::HashTable(word) => self.print_opaque("HASH-TABLE", word),
            ObjectRef::Structure(word) => self.print_structure(word),
            ObjectRef::Instance(word) => self.print_instance(word),
            ObjectRef::Function(word) => self.print_opaque("FUNCTION", word),
            ObjectRef::Closure(word) => self.print_opaque("CLOSURE", word),
            ObjectRef::Package(word) => self.print_opaque("PACKAGE", word),
            ObjectRef::Readtable(word) => self.print_opaque("READTABLE", word),
            ObjectRef::Stream(word) => self.print_opaque("STREAM", word),
            ObjectRef::Code(word) => self.print_opaque("CODE", word),
            _ => self.print_opaque("OBJECT", object),
        }
    }

    /// Print a CLOS-style instance. A non-escaping print (`PRINC`, and
    /// `FORMAT`'s `~A` directive, which is implemented in terms of it) of a
    /// condition prints its report text directly, matching `PRINT-OBJECT`'s
    /// standard method for conditions. A pathname prints as its namestring.
    /// [`Self::print_restart`] and [`Self::print_random_state`] describe how a
    /// restart and a random state print. Every other instance, and an escaping
    /// print (`PRIN1`) of a condition, falls back to the opaque
    /// `#<INSTANCE ...>` representation.
    fn print_instance(&mut self, object: Word) -> Result<(), PrintError> {
        if ncl_conditions::is_restart(self.ctx, self.runtime, object)? {
            return self.print_restart(object);
        }
        if !self.options.escape()
            && ncl_conditions::condition_class_of(self.ctx, object).is_ok()
            && let Some(report) = ncl_conditions::condition_report(self.ctx, object)
        {
            return self.write_str(&report);
        }
        if self.print_pathname(object)? || self.print_random_state(object)? {
            return Ok(());
        }
        self.print_opaque("INSTANCE", object)
    }

    /// Print a random state as a form that reads as a copy of it (CLHS
    /// 22.1.3.10). Returns whether `object` was printed. The form needs `#.`, so
    /// a random state has no readable form while `*read-eval*` is false.
    fn print_random_state(&mut self, object: Word) -> Result<bool, PrintError> {
        let instance = Instance::from_word(object);
        let class = instance_class(&*self.ctx, instance)?;
        if self.runtime.library_word("RANDOM-STATE") != Some(class) {
            return Ok(false);
        }
        let seed = slot_ref(&*self.ctx, instance, 0)?
            .as_fixnum()
            .ok_or(ObjectError::TypeError)?;
        if self.options.readably() {
            let object = HeapRootedWord::new(self.ctx, object)?;
            if variable_value(self.ctx, self.runtime, "*READ-EVAL*")? == Word::NIL {
                return Err(PrintError::NotReadable(object.get()));
            }
        }
        // The point keeps the seed decimal under every `*read-base*`.
        self.write_str(&format!("#.(NCL-EXT::%RANDOM-STATE-FROM-SEED {seed}.)"))?;
        Ok(true)
    }

    /// Print a restart: without escaping its report string, or its name when it
    /// has none, and otherwise the opaque `#<RESTART ...>` representation.
    /// [`write()`] calls the report function of the restart it is given;
    /// a restart inside another object prints as its name instead.
    fn print_restart(&mut self, restart: Word) -> Result<(), PrintError> {
        if self.options.escape() {
            return self.print_opaque("RESTART", restart);
        }
        let text = ncl_conditions::restart_text(self.ctx, restart)?;
        if text == Word::NIL {
            return self.print_opaque("RESTART", restart);
        }
        self.print(text)
    }

    fn print_structure(&mut self, object: Word) -> Result<(), PrintError> {
        let Some(layout) = structure_layout(&*self.ctx, object).ok() else {
            return self.print_opaque("STRUCTURE", object);
        };
        let Some(class) = self.runtime.structure_class(self.ctx, layout) else {
            return self.print_opaque("STRUCTURE", object);
        };
        let name = simple_vector_ref(&*self.ctx, class, 0)?;
        self.write_str("#S(")?;
        let text = self.symbol_text(name)?;
        let prefix = self.symbol_prefix(name, &text)?;
        self.write_str(&prefix)?;
        self.write_str(&text)?;
        let slots = simple_vector_ref(&*self.ctx, class, 4)?;
        let limit = self.options.length().map(crate::options::NonNegative::get);
        for index in 0..simple_vector_length(&*self.ctx, slots)? {
            if limit == Some(index) {
                self.write_str(" ...")?;
                break;
            }
            let descriptor = simple_vector_ref(&*self.ctx, slots, index)?;
            let slot_name = simple_vector_ref(&*self.ctx, descriptor, 0)?;
            self.write_char(' ')?;
            self.write_str(":")?;
            self.write_str(&self.symbol_text(slot_name)?)?;
            self.write_char(' ')?;
            self.print(structure_ref(&*self.ctx, object, index)?)?;
        }
        self.write_char(')')
    }
}

/// Decode an immediate character, or `None` for every other value.
pub const fn character_code(word: Word) -> Option<u32> {
    word.as_character()
}

/// Render `object` into `sink` under `options`.
///
/// Without escaping, a restart or condition with a report function prints as
/// the text that function writes. The function may allocate, so only `object`
/// itself is reported this way, never a part of it, and the caller must root
/// every other word it keeps.
///
/// # Errors
///
/// Returns a [`PrintError`] when an object accessor fails, when the sink
/// rejects a write, when the object has no readable form while
/// `*print-readably*` is true, or when a cycle is found while `*print-circle*`
/// is false.
pub fn write(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    sink: &mut dyn CharSink,
    options: &PrintOptions,
) -> Result<(), PrintError> {
    if !options.effective().escape()
        && let Some(text) = reported_text(ctx, runtime, object)?
    {
        return sink.write_str(&text);
    }
    let mut printer = Printer::new(ctx, runtime, sink, *options);
    if options.circle() {
        printer.enable_circle(object)?;
    }
    let result = printer.print(object);
    if let Some(circle) = &printer.circle {
        circle.finish();
    }
    result
}

/// The elements of `list`.
///
/// # Errors
///
/// Returns a type error when `list` is dotted or circular.
fn list_elements(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut elements = Vec::new();
    let mut seen = HashSet::new();
    while list != Word::NIL {
        if !list.is_cons() || !seen.insert(list) {
            return Err(ObjectError::TypeError);
        }
        elements.push(car(ctx, list)?);
        list = cdr(ctx, list)?;
    }
    Ok(elements)
}

/// The text that the report function of a restart or condition writes, or
/// `None` when `object` has no report function. The function runs with
/// escaping off, as the printing that calls it does.
fn reported_text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<String>, PrintError> {
    if !matches!(classify_object(ctx, object), ObjectRef::Instance(_)) {
        return Ok(None);
    }
    // The function, and its arguments before and after the stream.
    let (function, leading, trailing) = if ncl_conditions::is_restart(ctx, runtime, object)? {
        if let Some((control, arguments)) = ncl_conditions::restart_format_control(ctx, object)? {
            let Some(format) = runtime.function(ctx, "COMMON-LISP", "FORMAT") else {
                return Err(ObjectError::Unbound.into());
            };
            let mut trailing = vec![control];
            trailing.extend(list_elements(ctx, arguments)?);
            (format, None, trailing)
        } else {
            let Some(function) = ncl_conditions::restart_report_function(ctx, object)? else {
                return Ok(None);
            };
            (function, None, Vec::new())
        }
    } else {
        match ncl_conditions::report_function(ctx, object) {
            None => return Ok(None),
            Some(ReportFunction::Class(function)) => (function, Some(object), Vec::new()),
            Some(ReportFunction::FormatControl { control, arguments }) => {
                (control, None, list_elements(ctx, arguments)?)
            }
        }
    };
    let function = HeapRootedWord::new(ctx, function)?;
    let leading = HeapRootedWords::new(ctx, leading.as_slice())?;
    let trailing = HeapRootedWords::new(ctx, &trailing)?;
    let unescaped = [
        ("*PRINT-ESCAPE*", Word::NIL),
        ("*PRINT-READABLY*", Word::NIL),
    ];
    let (text, ()) = with_specials(ctx, runtime, &unescaped, |ctx| {
        capture_output(ctx, runtime, false, |ctx, stream| {
            let arguments = leading
                .iter()
                .chain(std::iter::once(stream))
                .chain(trailing.iter())
                .map(HeapRootedWord::get)
                .collect::<Vec<_>>();
            funcall(ctx, runtime, function.get(), &arguments).map(drop)
        })
    })?;
    Ok(Some(text.characters().iter().collect()))
}

/// Render `object` into a fresh Lisp string.
///
/// # Errors
///
/// Returns a [`PrintError`] when an object accessor fails, when the object has
/// no readable form while `*print-readably*` is true, when a cycle is found
/// while `*print-circle*` is false, or when the string allocation fails.
#[must_use = "the printed string is the result"]
pub fn write_to_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    options: &PrintOptions,
) -> Result<Word, PrintError> {
    let mut sink = StringSink::new();
    write(ctx, runtime, object, &mut sink, options)?;
    let characters: Vec<char> = sink.into_string().chars().collect();
    make_string(ctx, runtime, &characters).map_err(PrintError::from)
}
