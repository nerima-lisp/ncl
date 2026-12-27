//! A character source may fail at any call. Whatever the reader was doing at that
//! point, the failure must reach the caller of `read`.

#![expect(clippy::unwrap_used, reason = "Tests assert on reader behavior.")]

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Package, Parameter,
    ParameterType, Runtime, ThreadContext, Word, set_symbol_value,
};
use ncl_reader::{
    CharSource, ReadError, ReadOptions, ReadSuppression, Readtable, StringSource,
    make_dispatch_macro_character, read, read_delimited_list, set_dispatch_macro_character,
    set_macro_character,
};

/// A string source whose calls fail once `remaining` successful ones are spent.
struct FailingSource<'a> {
    inner: StringSource<'a>,
    remaining: usize,
    calls: usize,
}

impl<'a> FailingSource<'a> {
    fn new(text: &'a str, remaining: usize) -> Self {
        Self {
            inner: StringSource::new(text),
            remaining,
            calls: 0,
        }
    }

    fn spend(&mut self) -> Result<(), ReadError> {
        self.calls += 1;
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or(ReadError::InvalidCharacter)?;
        Ok(())
    }
}

impl CharSource for FailingSource<'_> {
    fn read_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        self.spend()?;
        self.inner.read_char(ctx, runtime)
    }

    fn peek_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        self.spend()?;
        self.inner.peek_char(ctx, runtime)
    }

    fn unread_char(&mut self, ch: char) {
        self.inner.unread_char(ch);
    }
}

/// Inputs that together reach every kind of syntax the reader consumes.
const INPUTS: &[&str] = &[
    "  ; line\n  symbol ",
    "|a b|c\\d ",
    "cl:car ",
    "cl::cdr ",
    ":key ",
    "123 ",
    "-1/2 ",
    "1.5e3 ",
    "\"a\\\"b\" ",
    "(a (b . c) . d) ",
    "(1 . 2 ; c\n #|c|#) ",
    "'x `(y ,z ,@w ,.v) ",
    "#'car ",
    "#(1 2) #3(1) ",
    "#*101 #5*1 ",
    "#:g ",
    "#.1 ",
    "#+common-lisp 1 2 ",
    "#-(or common-lisp (not and)) 1 2 ",
    "#| a #| b |# |# 1 ",
    "#\\a #\\Space ",
    "#b101 #o17 #x1F #d9 #36rZZ ",
    "#c(1 2) ",
    "#c (1 #|c|# 2) ",
    "#x-1/2 ",
    "#'(setf |a b|) ",
    "#a((1)) ",
    "#2a((1 2)) ",
    "#s(point :x 1) ",
    "#p\"/tmp/x\" ",
    "#1=(a . #1#) ",
    "#1=#(a #1# #2=\"s\" #2#) ",
    "#< ",
    "#",
    "#3",
    "#3q",
    "(a ",
    ") ",
];

fn context(runtime: &Runtime) -> ThreadContext {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime).unwrap();
    ctx
}

/// `ReadOptions` does not root its readtable, and reading allocates, so keep the
/// table in `table` and install it again before every read.
fn refresh<'a>(options: &'a mut ReadOptions, table: &HeapRootedWord) -> &'a ReadOptions {
    let table = ncl_readtables::Readtable::from_word(table.get());
    options.set_readtable(Readtable::from(table));
    options
}

fn root_readtable(ctx: &ThreadContext, options: &ReadOptions) -> HeapRootedWord {
    HeapRootedWord::new(ctx, options.readtable().object().as_word()).unwrap()
}

/// Read `text` once to count the source calls, then fail at each of them.
fn fail_at_every_call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    options: &mut ReadOptions,
    table: &HeapRootedWord,
    text: &str,
) {
    let mut source = FailingSource::new(text, usize::MAX);
    while let Ok(Some(_)) = read(ctx, runtime, &mut source, refresh(options, table)) {}
    for successful in 0..source.calls {
        let mut source = FailingSource::new(text, successful);
        let failure = loop {
            match read(ctx, runtime, &mut source, refresh(options, table)) {
                Ok(Some(_)) => {}
                Ok(None) => break None,
                Err(error) => break Some(error),
            }
        };
        assert_eq!(
            failure,
            Some(ReadError::InvalidCharacter),
            "{text:?} after {successful} calls"
        );
    }
}

#[test]
fn a_source_failure_propagates_from_every_syntax() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let table = root_readtable(&ctx, &options);
    for suppression in [ReadSuppression::Keep, ReadSuppression::Discard] {
        options.set_read_suppression(suppression);
        for text in INPUTS {
            fail_at_every_call(&mut ctx, &runtime, &mut options, &table, text);
        }
    }
}

#[test]
fn a_source_failure_propagates_from_a_delimited_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let table = root_readtable(&ctx, &options);
    let text = "1 ; c\n 2 . 3 )";
    let mut source = FailingSource::new(text, usize::MAX);
    let first = refresh(&mut options, &table);
    read_delimited_list(&mut ctx, &runtime, &mut source, first).unwrap();
    for successful in 0..source.calls {
        let mut source = FailingSource::new(text, successful);
        let again = refresh(&mut options, &table);
        let result = read_delimited_list(&mut ctx, &runtime, &mut source, again);
        assert_eq!(
            result.err(),
            Some(ReadError::InvalidCharacter),
            "after {successful} calls"
        );
    }
}

/// A macro function that leaves its stream alone and returns `NIL`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin requires a Result-returning callback."
)]
const fn ignore(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(Word::NIL)
}

#[test]
fn a_source_failure_propagates_around_user_macro_functions() {
    const PARAMETERS: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("STREAM"),
            ty: ParameterType::Any,
        },
        Parameter {
            name: BuiltinName::new("CHAR"),
            ty: ParameterType::Any,
        },
    ];
    const OPTIONAL: &[Parameter] = &[Parameter {
        name: BuiltinName::new("NUMBER"),
        ty: ParameterType::Any,
    }];
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    ncl_reader::register(&runtime, &mut ctx).unwrap();
    ncl_lib_streams::register_with_context(&runtime, &mut ctx).unwrap();
    let user = runtime
        .ensure_package(&mut ctx, "COMMON-LISP-USER")
        .unwrap();
    let user = HeapRootedWord::new(&ctx, user).unwrap();
    let common_lisp = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let (variable, _) = Package::from_word(common_lisp)
        .intern(&mut ctx, &runtime, "*PACKAGE*")
        .unwrap();
    set_symbol_value(&mut ctx, variable, user.get()).unwrap();
    for (name, lambda_list) in [
        ("IGNORE-MACRO", LambdaList::fixed(PARAMETERS)),
        (
            "IGNORE-DISPATCH",
            LambdaList::with_optional(PARAMETERS, OPTIONAL),
        ),
    ] {
        runtime
            .register_builtin(
                &mut ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new(name)),
                BuiltinImplementation::adapted(
                    Builtin {
                        lambda_list,
                        convention: BuiltinConvention::Adapted,
                    },
                    ignore,
                    |args| Ok(args.as_slice().to_vec()),
                )
                .with_nested_evaluation(),
            )
            .unwrap();
    }
    let extension = runtime.find_package(&ctx, "NCL-EXT").unwrap();
    let function = |ctx: &mut ThreadContext, name: &str| {
        let symbol = Package::from_word(extension)
            .intern(ctx, &runtime, name)
            .unwrap()
            .0;
        HeapRootedWord::new(ctx, symbol).unwrap()
    };
    let macro_function = function(&mut ctx, "IGNORE-MACRO");
    let dispatch_function = function(&mut ctx, "IGNORE-DISPATCH");
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let root = root_readtable(&ctx, &options);
    let table = || Readtable::from(ncl_readtables::Readtable::from_word(root.get()));
    let kind = ncl_reader::CustomMacroKind::Terminating;
    set_macro_character(
        &mut ctx,
        &runtime,
        table(),
        '!',
        Some(macro_function.get()),
        kind,
    )
    .unwrap();
    make_dispatch_macro_character(&mut ctx, &runtime, table(), '%', kind).unwrap();
    let dispatch = dispatch_function.get();
    set_dispatch_macro_character(&mut ctx, &runtime, table(), '%', '?', dispatch).unwrap();
    for text in ["!ab ", "%?ab ", "%12?ab ", "%"] {
        fail_at_every_call(&mut ctx, &runtime, &mut options, &root, text);
    }
}
