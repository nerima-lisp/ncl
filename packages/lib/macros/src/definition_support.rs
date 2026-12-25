//! Runtime support for definition-related accessors and generalized places.
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, CellError, FunctionObject, HeapRootedWord, LambdaList, LispError,
    ObjectError, ObjectType, Runtime, ThreadContext, Word, make_cons, rplaca, set_symbol_macro,
    symbol_function, symbol_is_macro, symbol_name, symbol_plist,
};

use crate::environment::{LocalOperator, local_operator};
use crate::form::{list, symbol};

#[path = "definition_support_documentation.rs"]
mod documentation;
#[path = "definition_support_places.rs"]
mod places;
use places::{
    compiler_macro_function_place, fdefinition_place, get_place, macro_function_place,
    symbol_function_place,
};
#[path = "definition_support_setters.rs"]
mod setters;

const CL: BuiltinPackage = BuiltinPackage::CommonLisp;

const SYMBOL: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("SYMBOL"),
    ty: ncl_object::ParameterType::Any,
};
const PROPERTY: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("PROPERTY"),
    ty: ncl_object::ParameterType::Any,
};
const VALUE: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ncl_object::ParameterType::Any,
};
const ENVIRONMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ENVIRONMENT"),
    ty: ncl_object::ParameterType::Any,
};
const DOCUMENTATION_TYPE: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("DOCUMENTATION-TYPE"),
    ty: ncl_object::ParameterType::Any,
};

fn checked_symbol(ctx: &mut ThreadContext, value: Word) -> Result<Word, ObjectError> {
    if symbol_name(ctx, value).is_err() {
        ctx.set_pending_lisp_error(LispError::TypeError {
            datum: value,
            expected: ObjectType::Symbol,
        });
        return Err(ObjectError::TypeError);
    }
    Ok(value)
}

fn checked_function(value: Word) -> Result<Word, ObjectError> {
    FunctionObject::try_from(value)
        .map(Word::from)
        .map_err(|_| ObjectError::TypeError)
}

fn setf_car_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    rplaca(ctx, args.required(1)?, value)?;
    Ok(value)
}

fn fdefinition_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let (name, is_setf) = ncl_object::function_name_base(ctx, runtime, args.required(0)?)?;
    let function = if is_setf {
        runtime.setf_function(ctx, name)?
    } else {
        Some(symbol_function(ctx, name)?)
    };
    let Some(function) = function.and_then(|word| FunctionObject::try_from(word).ok()) else {
        ctx.set_pending_lisp_error(LispError::CellError(CellError::UndefinedFunction {
            name: ncl_object::cell_owner(ctx, args.required(0)?),
        }));
        return Err(ObjectError::UndefinedFunction);
    };
    Ok(Word::from(function))
}

fn set_fdefinition_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let mut name = args.required(0)?;
    let mut function = checked_function(args.required(1)?)?;
    ncl_object::with_root(ctx, &mut name, |ctx, name| {
        ncl_object::with_root(ctx, &mut function, |ctx, function| {
            let (name, is_setf) = ncl_object::function_name_base(ctx, runtime, *name)?;
            if is_setf {
                runtime.set_setf_function(ctx, name, *function)?;
            } else {
                let object = ncl_object::Function::from_word(*function);
                return ncl_object::function_name(ctx, object)
                    .and_then(|current| {
                        if current == Word::NIL {
                            ncl_object::set_function_name(ctx, object, name)
                        } else {
                            Ok(())
                        }
                    })
                    .and_then(|()| {
                        ctx.write_object_slot(name, ncl_object::symbol_offset::FUNCTION, *function)
                    })
                    .and_then(|()| set_symbol_macro(ctx, name, false))
                    .map(|()| *function);
            }
            Ok(*function)
        })
    })
}

/// `(macro-function symbol &optional environment)`. A local definition in
/// `environment` hides the global one, and a local function is not a macro.
fn macro_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = checked_symbol(ctx, args.required(0)?)?;
    let name = HeapRootedWord::new(ctx, name)?;
    let environment = args.get(1).unwrap_or(Word::NIL);
    match local_operator(ctx, runtime, environment, name.get())? {
        Some(LocalOperator::Function) => return Ok(Word::NIL),
        Some(LocalOperator::Macro(expander)) => return Ok(expander),
        None => {}
    }
    if !symbol_is_macro(ctx, name.get())? {
        return Ok(Word::NIL);
    }
    let function = symbol_function(ctx, name.get())?;
    Ok(FunctionObject::try_from(function).map_or(Word::NIL, Word::from))
}

fn set_macro_function_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = checked_symbol(ctx, args.required(0)?)?;
    let function = checked_function(args.required(1)?)?;
    ctx.write_object_slot(name, ncl_object::symbol_offset::FUNCTION, function)?;
    set_symbol_macro(ctx, name, true)?;
    Ok(function)
}

fn compiler_macro_key(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut name: Word,
) -> Result<(Word, Word), ObjectError> {
    ncl_object::with_root(ctx, &mut name, |ctx, name| {
        if name.is_cons() {
            let setf = symbol(ctx, runtime, "SETF")?;
            let parts = crate::elements(ctx, *name)?;
            let [operator, actual] = parts.as_slice() else {
                return Err(ObjectError::TypeError);
            };
            if *operator != setf {
                return Err(ObjectError::TypeError);
            }
            let mut actual = checked_symbol(ctx, *actual)?;
            ncl_object::with_root(ctx, &mut actual, |ctx, actual| {
                let property = symbol(ctx, runtime, "NCL::SETF-COMPILER-MACRO")?;
                Ok((*actual, property))
            })
        } else {
            checked_symbol(ctx, *name)?;
            let property = symbol(ctx, runtime, "NCL::COMPILER-MACRO")?;
            Ok((*name, property))
        }
    })
}

fn compiler_macro_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let (name, property) = compiler_macro_key(ctx, runtime, args.required(0)?)?;
    get_property(ctx, name, property)
}

fn set_compiler_macro_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let mut name = args.required(0)?;
    let mut value = args.required(1)?;
    ncl_object::with_root(ctx, &mut name, |ctx, name| {
        ncl_object::with_root(ctx, &mut value, |ctx, value| {
            let (name, property) = compiler_macro_key(ctx, runtime, name.get())?;
            if value.get() != Word::NIL {
                checked_function(value.get())?;
            }
            let words = [name, property, value.get()];
            set_get_builtin(
                ctx,
                runtime,
                &BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new(),
            )?;
            Ok(value.get())
        })
    })
}

fn plist_property(
    ctx: &ThreadContext,
    mut plist: Word,
    property: Word,
) -> Result<Option<Word>, ObjectError> {
    while plist != Word::NIL {
        if !plist.is_cons() {
            return Err(ObjectError::TypeError);
        }
        let key = ncl_object::car(ctx, plist)?;
        let rest = ncl_object::cdr(ctx, plist)?;
        if !rest.is_cons() {
            return Err(ObjectError::TypeError);
        }
        if key == property {
            return ncl_object::car(ctx, rest).map(Some);
        }
        plist = ncl_object::cdr(ctx, rest)?;
    }
    Ok(None)
}

pub fn get_property(ctx: &ThreadContext, name: Word, property: Word) -> Result<Word, ObjectError> {
    symbol_name(ctx, name)?;
    Ok(plist_property(ctx, symbol_plist(ctx, name)?, property)?.unwrap_or(Word::NIL))
}

fn set_plist_property(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    plist: Word,
    property: Word,
    value: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, &[plist, property, value], |ctx, roots| {
        let mut current = roots[0].get(); // check-added-lines: allow(index) roots has the three fixed inputs above.
        while current != Word::NIL {
            if !current.is_cons() {
                return Err(ObjectError::TypeError);
            }
            let key = ncl_object::car(ctx, current)?;
            let rest = ncl_object::cdr(ctx, current)?;
            if !rest.is_cons() {
                return Err(ObjectError::TypeError);
            }
            // check-added-lines: allow(index) roots has the three fixed inputs above.
            if key == roots[1].get() {
                rplaca(ctx, rest, roots[2].get())?; // check-added-lines: allow(index) roots has the three fixed inputs above.
                return Ok(roots[0].get()); // check-added-lines: allow(index) roots has the three fixed inputs above.
            }
            current = ncl_object::cdr(ctx, rest)?;
        }
        let mut value_cell = make_cons(
            ctx,
            runtime,
            roots[2].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
            roots[0].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
        )?;
        ncl_object::with_root(ctx, &mut value_cell, |ctx, value_cell| {
            make_cons(
                ctx,
                runtime,
                roots[1].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
                *value_cell,
            )
        })
    })
}

fn set_property(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    property: Word,
    value: Word,
) -> Result<(), ObjectError> {
    checked_symbol(ctx, name)?;
    ncl_object::with_roots(ctx, &[name, property, value], |ctx, roots| {
        let plist = symbol_plist(ctx, roots[0].get())?; // check-added-lines: allow(index) roots has the three fixed inputs above.
        let mut plist = set_plist_property(
            ctx,
            runtime,
            plist,
            roots[1].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
            roots[2].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
        )?;
        ncl_object::with_root(ctx, &mut plist, |ctx, plist| {
            ctx.write_object_slot(
                roots[0].get(), // check-added-lines: allow(index) roots has the three fixed inputs above.
                ncl_object::symbol_offset::PLIST,
                *plist,
            )
        })
    })
}

fn get_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = checked_symbol(ctx, args.required(0)?)?;
    let value = plist_property(ctx, symbol_plist(ctx, name)?, args.required(1)?)?;
    let default = args.get(2);
    Ok(value.or(default).unwrap_or(Word::NIL))
}

fn set_get_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let name = checked_symbol(ctx, args.required(0)?)?;
    let property = args.required(1)?;
    let value = args.required(2)?;
    let mut plist = symbol_plist(ctx, name)?;
    while plist != Word::NIL {
        if !plist.is_cons() {
            return Err(ObjectError::TypeError);
        }
        let rest = ncl_object::cdr(ctx, plist)?;
        if !rest.is_cons() {
            return Err(ObjectError::TypeError);
        }
        if ncl_object::car(ctx, plist)? == property {
            rplaca(ctx, rest, value)?;
            return Ok(value);
        }
        plist = ncl_object::cdr(ctx, rest)?;
    }
    let old_plist = symbol_plist(ctx, name)?;
    ncl_object::with_roots(ctx, &[name, property, value, old_plist], |ctx, roots| {
        let value = roots[2].get(); // check-added-lines: allow(index) roots has the four fixed inputs above.
        let old_plist = roots[3].get(); // check-added-lines: allow(index) roots has the four fixed inputs above.
        let mut value_cell = make_cons(ctx, runtime, value, old_plist)?;
        ncl_object::with_root(ctx, &mut value_cell, |ctx, value_cell| {
            let property = roots[1].get(); // check-added-lines: allow(index) roots has the four fixed inputs above.
            let next = make_cons(ctx, runtime, property, *value_cell)?;
            let name = roots[0].get(); // check-added-lines: allow(index) roots has the four fixed inputs above.
            ctx.write_object_slot(name, ncl_object::symbol_offset::PLIST, next)?;
            Ok(roots[2].get()) // check-added-lines: allow(index) roots has the four fixed inputs above.
        })
    })
}

const BUILTINS: &[(BuiltinPackage, &str, ncl_object::RustBuiltin, LambdaList)] = &[
    (
        BuiltinPackage::NclExt,
        "SETF-CAR-FUNCTION",
        setf_car_builtin,
        LambdaList::fixed(&[VALUE, SYMBOL]),
    ),
    (
        CL,
        "FDEFINITION",
        fdefinition_builtin,
        LambdaList::fixed(&[SYMBOL]),
    ),
    (
        BuiltinPackage::NclExt,
        "FDEFINITION-SET",
        set_fdefinition_builtin,
        LambdaList::fixed(&[SYMBOL, VALUE]),
    ),
    (
        CL,
        "MACRO-FUNCTION",
        macro_function_builtin,
        LambdaList::with_optional(&[SYMBOL], &[ENVIRONMENT]),
    ),
    (
        BuiltinPackage::NclExt,
        "MACRO-FUNCTION-SET",
        set_macro_function_builtin,
        LambdaList::fixed(&[SYMBOL, VALUE]),
    ),
    (
        CL,
        "COMPILER-MACRO-FUNCTION",
        compiler_macro_function_builtin,
        LambdaList::with_optional(&[SYMBOL], &[VALUE]),
    ),
    (
        BuiltinPackage::NclExt,
        "COMPILER-MACRO-FUNCTION-SET",
        set_compiler_macro_function_builtin,
        LambdaList::fixed(&[SYMBOL, VALUE]),
    ),
    (
        BuiltinPackage::NclExt,
        "DOCUMENTATION-SET",
        documentation::set_documentation_builtin,
        LambdaList::fixed(&[SYMBOL, DOCUMENTATION_TYPE, VALUE]),
    ),
    (
        CL,
        "GET",
        get_builtin,
        LambdaList::with_optional(&[SYMBOL, PROPERTY], &[VALUE]),
    ),
    (
        CL,
        "DOCUMENTATION",
        documentation::documentation_builtin,
        LambdaList::fixed(&[SYMBOL, DOCUMENTATION_TYPE]),
    ),
    (
        BuiltinPackage::NclExt,
        "GET-SET",
        set_get_builtin,
        LambdaList::fixed(&[SYMBOL, PROPERTY, VALUE]),
    ),
];
pub fn register_runtime_support(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    for (name, place) in [
        (
            "FDEFINITION",
            fdefinition_place as ncl_object::PlaceExpander,
        ),
        (
            "MACRO-FUNCTION",
            macro_function_place as ncl_object::PlaceExpander,
        ),
        (
            "COMPILER-MACRO-FUNCTION",
            compiler_macro_function_place as ncl_object::PlaceExpander,
        ),
        ("GET", get_place as ncl_object::PlaceExpander),
        ("SYMBOL-FUNCTION", symbol_function_place),
    ] {
        let mut symbol = symbol(ctx, runtime, name)?;
        ncl_object::with_root(ctx, &mut symbol, |ctx, symbol| {
            runtime.register_place_expander(ctx, *symbol, place)
        })?;
    }
    for (package, builtin_name, callback, params) in BUILTINS.iter().chain(setters::BUILTINS) {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(*package, BuiltinName::new(builtin_name)),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: *params,
                    convention: if params.is_direct() {
                        BuiltinConvention::Direct(Arity::exact(
                            u8::try_from(params.required.len()).map_err(|_| ObjectError::Layout)?,
                        ))
                    } else {
                        BuiltinConvention::Adapted
                    },
                },
                *callback,
            ),
        )?;
    }
    let mut function = runtime
        .function(ctx, "NCL-EXT", "SETF-CAR-FUNCTION")
        .ok_or(ObjectError::Layout)?;
    ncl_object::with_root(ctx, &mut function, |ctx, function| {
        let car = symbol(ctx, runtime, "CAR")?;
        runtime.set_setf_function(ctx, car, *function)
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "definition_support_tests.rs"]
mod tests;
