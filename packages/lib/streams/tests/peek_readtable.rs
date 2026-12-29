//! The readtable `(peek-char t)` consults for the whitespace it skips.

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_simple_vector,
    make_string, set_symbol_value,
};
use ncl_readtables::{SYNTAX_WHITESPACE, make_readtable};

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    runtime.call_builtin(ctx, function, arguments)
}

/// What `*READTABLE*` holds while peeking.
#[derive(Clone, Copy)]
enum Current<'a> {
    Unbound,
    WithoutSyntaxTable,
    Syntax(&'a [Word]),
}

/// Peek past whitespace in `"xa"` under `current`.
fn peek(current: Current<'_>) -> Result<Word, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_streams::register(&runtime, &mut ctx)?;
    let syntax = match current {
        Current::Unbound => None,
        Current::WithoutSyntaxTable => Some(Word::NIL),
        Current::Syntax(entries) => Some(make_simple_vector(&mut ctx, &runtime, entries)?),
    };
    if let Some(syntax) = syntax {
        let table = make_readtable(&mut ctx, &runtime, syntax, Word::NIL, Word::NIL)?;
        let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
        let (symbol, _) = Package::from_word(package).intern(&mut ctx, &runtime, "*READTABLE*")?;
        set_symbol_value(&mut ctx, symbol, table.into())?;
    }
    let text = make_string(&mut ctx, &runtime, &['x', 'a'])?;
    let stream = call(&runtime, &mut ctx, "MAKE-STRING-INPUT-STREAM", &[text])?;
    call(&runtime, &mut ctx, "PEEK-CHAR", &[Word::TRUE, stream])
}

#[test]
fn the_readtable_decides_what_peek_char_skips() {
    let mut entries = [Word::NIL; 128];
    entries[usize::from(b'x')] = Word::fixnum(SYNTAX_WHITESPACE);
    assert_eq!(peek(Current::Unbound), Ok(Word::character(u32::from('x'))));
    assert_eq!(
        peek(Current::Syntax(&entries)),
        Ok(Word::character(u32::from('a')))
    );
    assert_eq!(
        peek(Current::WithoutSyntaxTable),
        Err(ObjectError::TypeError)
    );
}
