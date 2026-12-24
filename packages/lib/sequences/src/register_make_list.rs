use ncl_object::{
    Builtin, BuiltinArgs, BuiltinName, Local, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, Scope, ThreadContext, Word,
};

use super::super::nonnegative_count;
use crate::domain::keywords::parse_keywords;

const SIZE: Parameter = Parameter {
    name: BuiltinName::new("SIZE"),
    ty: ParameterType::Integer,
};
pub(super) const DESCRIPTOR: Builtin = super::super::keyed(&[SIZE]);

pub(super) fn make_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let count = nonnegative_count(ctx, runtime, args.required(0)?)?;
    let pairs = args.as_slice().get(1..).ok_or(ObjectError::TypeError)?;
    let initial = parse_keywords(ctx, runtime, pairs, &["INITIAL-ELEMENT"])?.get("INITIAL-ELEMENT");
    let mut scope = Scope::new(ctx);
    let element = scope.root::<Word>(Local::from_word(initial.unwrap_or(Word::NIL)));
    let mut result = scope.root::<Word>(Local::from_word(Word::NIL));
    for _ in 0..count {
        result = scope.make_cons(runtime, element, result)?;
    }
    values.clear();
    Ok(scope.get(result).as_word())
}
