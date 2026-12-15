use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinName, LambdaList, Local, MultipleValues,
    ObjectError, Parameter, ParameterType, Runtime, Scope, ThreadContext, Word,
};

use super::super::nonnegative_count;

const SIZE: Parameter = Parameter {
    name: BuiltinName::new("SIZE"),
    ty: ParameterType::Integer,
};
pub(super) const DESCRIPTOR: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(&[SIZE], super::super::REST),
    convention: BuiltinConvention::Adapted,
};

fn name_is(ctx: &ThreadContext, name: Word, expected: &str) -> bool {
    ncl_object::string_length(ctx, name).ok() == Some(expected.len())
        && expected
            .chars()
            .enumerate()
            .all(|(index, character)| ncl_object::string_ref(ctx, name, index) == Ok(character))
}

pub(super) fn make_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let count = nonnegative_count(ctx, args.required(0)?)?;
    let pairs = args.as_slice().get(1..).ok_or(ObjectError::TypeError)?;
    if !pairs.len().is_multiple_of(2) {
        return Err(ObjectError::TypeError);
    }
    let keyword_package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let mut initial = None;
    let mut allow_other = None;
    let mut unknown = false;
    for pair in pairs.as_chunks::<2>().0 {
        let [key, value] = pair;
        let name = ncl_object::symbol_name(ctx, *key)?;
        let keyword = ncl_object::symbol_package(ctx, *key)? == keyword_package;
        if keyword && name_is(ctx, name, "INITIAL-ELEMENT") {
            initial.get_or_insert(*value);
        } else if keyword && name_is(ctx, name, "ALLOW-OTHER-KEYS") {
            allow_other.get_or_insert(*value != Word::NIL);
        } else {
            unknown = true;
        }
    }
    if unknown && !allow_other.unwrap_or(false) {
        return Err(ObjectError::TypeError);
    }
    let mut scope = Scope::new(ctx);
    let element = scope.root::<Word>(Local::from_word(initial.unwrap_or(Word::NIL)));
    let mut result = scope.root::<Word>(Local::from_word(Word::NIL));
    for _ in 0..count {
        result = scope.make_cons(runtime, element, result)?;
    }
    values.clear();
    Ok(scope.get(result).as_word())
}
