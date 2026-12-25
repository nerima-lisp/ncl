use super::{get_property, plist_property, set_plist_property, set_property};
use crate::form::{elements, symbol};
use ncl_object::{
    BuiltinArgs, ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word, classify_object,
};

fn defsetf_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut name: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_root(ctx, &mut name, |ctx, name| {
        let mut property = symbol(ctx, runtime, "NCL::DEFINITION")?;
        ncl_object::with_root(ctx, &mut property, |ctx, property| {
            let definition = get_property(ctx, *name, *property)?;
            if !definition.is_cons() {
                return Ok(Word::NIL);
            }
            let documentation = elements(ctx, definition)?.get(1).copied();
            Ok(documentation
                .filter(|word| matches!(classify_object(ctx, *word), ObjectRef::String(_)))
                .unwrap_or(Word::NIL))
        })
    })
}

pub(super) fn documentation_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let kind = args.required(1)?;
    if matches!(classify_object(ctx, name), ObjectRef::Package(_)) {
        if kind != Word::TRUE {
            return Err(ObjectError::TypeError);
        }
        return Package::from_word(name).documentation(ctx);
    }
    // A function object keeps no documentation string of its own.
    if matches!(
        classify_object(ctx, name),
        ObjectRef::Function(_) | ObjectRef::Closure(_)
    ) {
        return Ok(Word::NIL);
    }
    if !matches!(classify_object(ctx, name), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    ncl_object::with_roots(ctx, &[name, kind], |ctx, roots| {
        let mut documentation_key = symbol(ctx, runtime, "NCL::DOCUMENTATION")?;
        ncl_object::with_root(ctx, &mut documentation_key, |ctx, documentation_key| {
            let table = get_property(
                ctx,
                roots[0].get(), // check-added-lines: allow(index) roots has the two required arguments above.
                *documentation_key,
            )?;
            if let Some(documentation) = plist_property(
                ctx,
                table,
                roots[1].get(), // check-added-lines: allow(index) roots has the two required arguments above.
            )? {
                return Ok(documentation);
            }
            let mut setf = symbol(ctx, runtime, "SETF")?;
            ncl_object::with_root(ctx, &mut setf, |ctx, setf| {
                // check-added-lines: allow(index) roots has the two required arguments above.
                if roots[1].get() == *setf {
                    defsetf_documentation(
                        ctx,
                        runtime,
                        roots[0].get(), // check-added-lines: allow(index) roots has the two required arguments above.
                    )
                } else {
                    Ok(Word::NIL)
                }
            })
        })
    })
}

pub(super) fn set_documentation_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let kind = args.required(1)?;
    let value = args.required(2)?;
    if value != Word::NIL && !matches!(classify_object(ctx, value), ObjectRef::String(_)) {
        return Err(ObjectError::TypeError);
    }
    if matches!(classify_object(ctx, name), ObjectRef::Package(_)) {
        if kind != Word::TRUE {
            return Err(ObjectError::TypeError);
        }
        Package::from_word(name).set_documentation(ctx, value)?;
        return Ok(value);
    }
    if matches!(classify_object(ctx, name), ObjectRef::Symbol(_)) {
        return ncl_object::with_roots(ctx, &[name, kind, value], |ctx, roots| {
            let mut documentation_key = symbol(ctx, runtime, "NCL::DOCUMENTATION")?;
            ncl_object::with_root(ctx, &mut documentation_key, |ctx, documentation_key| {
                let name = roots[0]; // check-added-lines: allow(index) roots has the three required arguments above.
                let kind = roots[1]; // check-added-lines: allow(index) roots has the three required arguments above.
                let value = roots[2]; // check-added-lines: allow(index) roots has the three required arguments above.
                let table = get_property(ctx, name.get(), *documentation_key)?;
                let table = set_plist_property(ctx, runtime, table, kind.get(), value.get())?;
                set_property(ctx, runtime, name.get(), *documentation_key, table)?;
                Ok(value.get())
            })
        });
    }
    Err(ObjectError::TypeError)
}
