//! A runtime with the reader and streams, and a printer for what it reads.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    Bignum, BuiltinFunctionCaller, Complex, FunctionArguments, FunctionCaller, FunctionDesignator,
    HeapRootedWord, LispError, MultipleValues, ObjectError, ObjectRef, Package, Ratio, Runtime,
    Symbol, ThreadContext, Word, bignum_limbs, bignum_sign, car, cdr, classify_object,
    complex_imag, complex_real, make_string, ratio_denominator, ratio_numerator, set_symbol_value,
    simple_vector_length, simple_vector_ref, string_length, string_ref, symbol_name,
    symbol_package,
};
use ncl_reader::{ReadError, ReadOptions, ReadSuppression, read_from_string};

pub struct Lisp {
    pub runtime: Runtime,
    pub ctx: ThreadContext,
}

impl Lisp {
    pub fn new() -> Self {
        let mut lisp = Self::without_streams();
        lisp.ctx.set_gc_stress(false);
        ncl_lib_streams::register_with_context(&lisp.runtime, &mut lisp.ctx).unwrap();
        lisp.ctx.set_gc_stress(true);
        lisp
    }

    pub fn without_streams() -> Self {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_reader::register(&runtime, &mut ctx).unwrap();
        let mut lisp = Self { runtime, ctx };
        let user = lisp
            .runtime
            .ensure_package(&mut lisp.ctx, "COMMON-LISP-USER")
            .unwrap();
        let user = lisp.root(user);
        lisp.set("*PACKAGE*", &user);
        lisp.ctx.set_gc_stress(true);
        lisp.ctx.set_strict_forwarding(true);
        lisp
    }

    pub fn root(&self, word: Word) -> HeapRootedWord {
        HeapRootedWord::new(&self.ctx, word).unwrap()
    }

    pub fn symbol(&mut self, package: &str, name: &str) -> HeapRootedWord {
        let package = self.runtime.find_package(&self.ctx, package).unwrap();
        let (symbol, _) = Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .unwrap();
        self.root(symbol)
    }

    pub fn set(&mut self, variable: &str, value: &HeapRootedWord) {
        let variable = self.symbol("COMMON-LISP", variable);
        set_symbol_value(&mut self.ctx, variable.get(), value.get()).unwrap();
    }

    pub fn string(&mut self, text: &str) -> HeapRootedWord {
        let chars = text.chars().collect::<Vec<_>>();
        let string = make_string(&mut self.ctx, &self.runtime, &chars).unwrap();
        self.root(string)
    }

    pub fn call(
        &mut self,
        package: &str,
        name: &str,
        arguments: &[&HeapRootedWord],
    ) -> Result<HeapRootedWord, ObjectError> {
        let symbol = self.symbol(package, name);
        let arguments = arguments.iter().map(|word| word.get()).collect::<Vec<_>>();
        let value = BuiltinFunctionCaller.call_function(
            &mut self.ctx,
            &self.runtime,
            FunctionDesignator::Symbol(Symbol::from_word(symbol.get())),
            FunctionArguments::new(&arguments),
            &mut MultipleValues::default(),
        )?;
        Ok(self.root(value))
    }

    /// Take the pending condition and tell whether it is a `READER-ERROR`.
    pub const fn take_reader_error(&mut self) -> bool {
        matches!(
            self.ctx.take_pending_lisp_error(),
            Some(LispError::Condition(ConditionErrorData::ReaderError { .. }))
        )
    }

    /// Read `text` with the standard options after `configure` changed them.
    pub fn read_with(
        &mut self,
        text: &str,
        configure: impl FnOnce(&mut ReadOptions),
    ) -> Result<HeapRootedWord, ReadError> {
        let mut options = ReadOptions::standard(&mut self.ctx, &self.runtime).unwrap();
        configure(&mut options);
        let form = read_from_string(&mut self.ctx, &self.runtime, text, &options)?;
        Ok(self.root(form.ok_or(ReadError::UnexpectedEof)?))
    }

    pub fn read(&mut self, text: &str) -> Result<HeapRootedWord, ReadError> {
        self.read_with(text, |_| {})
    }

    pub fn read_suppressed(&mut self, text: &str) -> Result<HeapRootedWord, ReadError> {
        self.read_with(text, |options| {
            options.set_read_suppression(ReadSuppression::Discard);
        })
    }

    /// The printed form of what `text` reads as, or its error.
    pub fn shown(&mut self, text: &str) -> Result<String, ReadError> {
        let form = self.read(text)?;
        Ok(self.show(form.get()))
    }

    pub fn text(&self, string: Word) -> String {
        (0..string_length(&self.ctx, string).unwrap())
            .map(|index| string_ref(&self.ctx, string, index).unwrap())
            .collect()
    }

    /// Print an acyclic form; symbols print as their bare names.
    pub fn show(&self, form: Word) -> String {
        let kind = classify_object(&self.ctx, form);
        if let ObjectRef::Fixnum(value) = kind {
            return value.to_string();
        }
        if let ObjectRef::String(string) = kind {
            return format!("{:?}", self.text(string));
        }
        if let ObjectRef::Symbol(symbol) = kind {
            let name = self.text(symbol_name(&self.ctx, symbol).unwrap());
            let home = symbol_package(&self.ctx, symbol).unwrap();
            let prefix = if home == Word::NIL { "#:" } else { "" };
            return format!("{prefix}{name}");
        }
        if let ObjectRef::Bignum(word) = kind {
            let bignum = Bignum::from_word(word);
            let sign = if bignum_sign(&self.ctx, bignum).unwrap() {
                "-"
            } else {
                "+"
            };
            return format!("{sign}{:x?}", bignum_limbs(&self.ctx, bignum).unwrap());
        }
        if let ObjectRef::Ratio(word) = kind {
            let ratio = Ratio::from_word(word);
            let numerator = ratio_numerator(&self.ctx, ratio).unwrap();
            let denominator = ratio_denominator(&self.ctx, ratio).unwrap();
            return format!("{}/{}", self.show(numerator), self.show(denominator));
        }
        if let ObjectRef::Complex(word) = kind {
            let complex = Complex::from_word(word);
            let real = complex_real(&self.ctx, complex).unwrap();
            let imaginary = complex_imag(&self.ctx, complex).unwrap();
            return format!("#C({} {})", self.show(real), self.show(imaginary));
        }
        if let ObjectRef::SimpleVector(vector) = kind {
            let elements = (0..simple_vector_length(&self.ctx, vector).unwrap())
                .map(|index| self.show(simple_vector_ref(&self.ctx, vector, index).unwrap()))
                .collect::<Vec<_>>();
            return format!("#({})", elements.join(" "));
        }
        if form.is_cons() {
            return self.show_list(form);
        }
        panic!("no printed form for {kind:?}");
    }

    fn show_list(&self, list: Word) -> String {
        let mut items = Vec::new();
        let mut rest = list;
        while rest.is_cons() {
            items.push(self.show(car(&self.ctx, rest).unwrap()));
            rest = cdr(&self.ctx, rest).unwrap();
        }
        if rest != Word::NIL {
            items.push(format!(". {}", self.show(rest)));
        }
        format!("({})", items.join(" "))
    }
}
