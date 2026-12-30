//! Builtins that mutate the handler chain.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionDesignator, HeapRootedWord, HeapRootedWords, LambdaList,
    LispError, MultipleValues, ObjectError, ObjectType, Parameter, ParameterType, Runtime,
    ThreadContext, Word, make_cons,
};

use crate::condition_builtins::{ONE_ANY, condition_class_designator, condition_object_error};
use crate::list::proper_list;
use crate::records;
use crate::type_errors::type_error;

const TWO_ANY: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("CLASS"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("HANDLER"),
        ty: ParameterType::Any,
    },
];
const HANDLER_GROUP_ARGUMENTS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("CONDITIONS"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("HANDLERS"),
        ty: ParameterType::Any,
    },
];

pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let push = Builtin {
        lambda_list: LambdaList::fixed(TWO_ANY),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("PUSH-HANDLER")),
        BuiltinImplementation::direct(push, push_handler_builtin),
    )?;
    let push_group = Builtin {
        lambda_list: LambdaList::fixed(HANDLER_GROUP_ARGUMENTS),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::NclExt,
            BuiltinName::new("PUSH-HANDLER-GROUP"),
        ),
        BuiltinImplementation::direct(push_group, push_handler_group_builtin),
    )?;
    let pop = Builtin {
        lambda_list: LambdaList::fixed(ONE_ANY),
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("POP-HANDLER")),
        BuiltinImplementation::direct(pop, pop_handler_builtin),
    )?;
    Ok(())
}

/// Reject a handler that is neither a function nor a symbol with a
/// `TYPE-ERROR`. A symbol stays a symbol and is resolved when it is called.
fn require_function_designator(ctx: &mut ThreadContext, handler: Word) -> Result<(), ObjectError> {
    if let Err(error) = FunctionDesignator::try_from_word(ctx, handler) {
        ctx.set_pending_lisp_error(LispError::TypeError {
            datum: handler,
            expected: ObjectType::Function,
        });
        return Err(error);
    }
    Ok(())
}

/// What a handler record matches conditions against for `specifier`: the
/// condition class it designates, or `(typep . specifier)` for any other type
/// specifier.
fn handler_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Word, ObjectError> {
    let specifier = HeapRootedWord::new(ctx, specifier)?;
    let expanded = ncl_types::expand_deftype_specifier(ctx, runtime, specifier.get())?;
    let specifier = HeapRootedWord::new(ctx, expanded)?;
    if let Some(class) = condition_class_designator(ctx, runtime, specifier.get()) {
        return Ok(class);
    }
    check_type_specifier(ctx, runtime, specifier.get())?;
    let typep = runtime
        .function(ctx, "COMMON-LISP", "TYPEP")
        .ok_or(ObjectError::UndefinedFunction)?;
    make_cons(ctx, runtime, typep, specifier.get())
}

/// Signal a `TYPE-ERROR` when a handler type specifier cannot be decided, such
/// as a misspelled type name, so that the handler is not silently skipped.
fn check_type_specifier(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<(), ObjectError> {
    let specifier = HeapRootedWord::new(ctx, specifier)?;
    if condition_class_designator(ctx, runtime, specifier.get()).is_some() {
        return Ok(());
    }
    if specifier.get().is_cons() {
        let operator = ncl_object::car(ctx, specifier.get())?;
        let operator = crate::register::symbol_text(ctx, operator).unwrap_or_default();
        if matches!(operator.as_str(), "AND" | "OR" | "NOT") {
            let rest = HeapRootedWord::new(ctx, ncl_object::cdr(ctx, specifier.get())?)?;
            while rest.get() != Word::NIL {
                let operand = ncl_object::car(ctx, rest.get())?;
                check_type_specifier(ctx, runtime, operand)?;
                rest.set(ncl_object::cdr(ctx, rest.get())?);
            }
            return Ok(());
        }
    }
    match ncl_types::parse::parse_type_specifier_with_runtime(ctx, runtime, specifier.get()) {
        Err(ncl_types::TypeError::Object(error @ ObjectError::Storage(_))) => Err(error),
        Ok(ncl_types::TypeSpecifier::Deftype { .. }) | Err(_) => {
            Err(type_error(ctx, runtime, specifier.get(), "CONDITION"))
        }
        Ok(_) => Ok(()),
    }
}

/// The token a push returns and `POP-HANDLER` takes: the depth of the chain the
/// push extended. Lisp code never holds a handler record, so it cannot rearrange
/// the chain.
fn chain_token(ctx: &ThreadContext, chain: crate::HandlerChain) -> Result<Word, ObjectError> {
    let head = chain.as_word();
    if head == Word::NIL {
        return Ok(Word::fixnum(0));
    }
    records::cluster_record_depth(ctx, head).map(Word::fixnum)
}

fn push_handler_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(1)
        .and_then(|handler| require_function_designator(ctx, handler))?;
    let handler = HeapRootedWord::new(ctx, args.required(1)?)?;
    let class = handler_class(ctx, runtime, args.required(0)?)?;
    let class = crate::ConditionClass::from_word(class);
    let chain =
        crate::push_handler(ctx, runtime, class, handler.get()).map_err(condition_object_error)?;
    chain_token(ctx, chain)
}

fn pop_handler_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let depth = args
        .required(0)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    let mut head = records::cluster_head(ctx);
    while head != Word::NIL && records::cluster_record_depth(ctx, head)? > depth {
        head = records::record_previous(ctx, head)?;
    }
    crate::pop_handler(ctx, runtime, crate::HandlerChain::from_word(head));
    Ok(Word::NIL)
}

fn push_handler_group_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition_names = HeapRootedWords::new(ctx, &proper_list(ctx, args.required(0)?)?)?;
    let handler_values = HeapRootedWords::new(ctx, &proper_list(ctx, args.required(1)?)?)?;
    if condition_names.len() != handler_values.len() {
        return Err(ObjectError::TypeError);
    }
    for handler in handler_values.iter() {
        require_function_designator(ctx, handler.get())?;
    }
    let mut condition_classes = HeapRootedWords::default();
    for specifier in condition_names.iter() {
        let class = handler_class(ctx, runtime, specifier.get())?;
        condition_classes.push(ctx, class)?;
    }
    let handlers = condition_classes
        .iter()
        .zip(handler_values.iter())
        .map(|(class, handler)| (crate::ConditionClass::from_word(class.get()), handler.get()))
        .collect::<Vec<_>>();
    let chain =
        crate::push_handler_group(ctx, runtime, &handlers).map_err(condition_object_error)?;
    chain_token(ctx, chain)
}
