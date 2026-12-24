use crate::argument_errors::type_error;
use crate::introspection::package_arg;
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectType, Runtime, ThreadContext, Word,
};
use std::sync::atomic::{AtomicU64, Ordering};

/// Numbers for generated names; `GENTEMP` leaves `*GENSYM-COUNTER*` alone.
static NEXT_SUFFIX: AtomicU64 = AtomicU64::new(0);

pub(super) fn gentemp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let prefix = if let Some(word) = args.get(0) {
        let Some(prefix) = ncl_arrays::string_text(ctx, word)? else {
            return Err(type_error(ctx, word, ObjectType::String));
        };
        prefix.into_iter().collect()
    } else {
        "T".to_owned()
    };
    let package = package_arg(ctx, runtime, args, 1)?;
    loop {
        let suffix = NEXT_SUFFIX.fetch_add(1, Ordering::Relaxed);
        let name = format!("{prefix}{suffix}");
        if package.find_symbol_by_name(ctx, &name)?.is_none() {
            return package
                .intern(ctx, runtime, &name)
                .map(|(symbol, _)| symbol);
        }
    }
}

#[cfg(test)]
#[path = "tests/gentemp.rs"]
mod tests;
