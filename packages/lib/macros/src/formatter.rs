//! FORMATTER expands into a lambda that hands its control string to the
//! runtime half registered by `ncl-lib-format`.

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object, with_root, with_roots,
};

use crate::{elements, fresh_symbol, list, symbol};

pub fn expand_formatter_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    input: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let form = input.get(0).ok_or(ObjectError::TypeError)?;
    let parts = elements(ctx, form)?;
    let [_, control] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    if !matches!(classify_object(ctx, *control), ObjectRef::String(_)) {
        return Err(ObjectError::TypeError);
    }
    let mut control = *control;
    with_root(ctx, &mut control, |ctx, control| {
        let mut stream = fresh_symbol(ctx, runtime)?;
        with_root(ctx, &mut stream, |ctx, stream| {
            let mut arguments = fresh_symbol(ctx, runtime)?;
            with_root(ctx, &mut arguments, |ctx, arguments| {
                expansion(ctx, runtime, &[*control, *stream, *arguments])
            })
        })
    })
}

/// `#'(lambda (stream &rest arguments) (ncl-ext::%formatter stream control arguments))`
/// from `[control, stream, arguments]`.
fn expansion(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    words: &[Word],
) -> Result<Word, ObjectError> {
    with_roots(ctx, words, |ctx, roots| {
        let [control, stream, arguments] = roots else {
            return Err(ObjectError::Layout);
        };
        let runtime_call = symbol(ctx, runtime, "NCL-EXT::%FORMATTER")?;
        let mut body = list(
            ctx,
            runtime,
            &[runtime_call, **stream, **control, **arguments],
        )?;
        with_root(ctx, &mut body, |ctx, body| {
            let rest = symbol(ctx, runtime, "&REST")?;
            let mut parameters = list(ctx, runtime, &[**stream, rest, **arguments])?;
            with_root(ctx, &mut parameters, |ctx, parameters| {
                let head = symbol(ctx, runtime, "LAMBDA")?;
                let mut lambda = list(ctx, runtime, &[head, *parameters, *body])?;
                with_root(ctx, &mut lambda, |ctx, lambda| {
                    let head = symbol(ctx, runtime, "FUNCTION")?;
                    list(ctx, runtime, &[head, *lambda])
                })
            })
        })
    })
}
