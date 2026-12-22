use ncl_hash_tables::{HashTable, HashTest, Weakness, new_with_options};
use ncl_object::package::{nil, truth};
use ncl_object::typed::FunctionDesignator;
use ncl_object::{
    BuiltinArgs, BuiltinFunctionCaller, BuiltinName, Function, FunctionArguments, FunctionCaller,
    LambdaList, LispError, MultipleValues, ObjectError, ObjectRef, ObjectType, Package, Parameter,
    ParameterType, Runtime, ThreadContext, Word, classify_object, function_name, pop_root,
    push_root,
};

use super::similarity::similarity_hash;
use super::{register_one, register_one_ncl, symbol_text};

const OBJECT: Parameter = Parameter {
    name: BuiltinName::new("OBJECT"),
    ty: ParameterType::Any,
};
const KEY: Parameter = Parameter {
    name: BuiltinName::new("KEY"),
    ty: ParameterType::Any,
};
const TABLE: Parameter = Parameter {
    name: BuiltinName::new("TABLE"),
    ty: ParameterType::Any,
};
const VALUE: Parameter = Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
};
const CALLBACK: Parameter = Parameter {
    name: BuiltinName::new("FUNCTION"),
    ty: ParameterType::FunctionDesignator,
};
const OPTIONS: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};

fn table(ctx: &mut ThreadContext, word: Word) -> Result<HashTable, ObjectError> {
    if let ObjectRef::HashTable(word) = classify_object(ctx, word) {
        return Ok(HashTable::from_word(word));
    }
    ctx.set_pending_lisp_error(LispError::TypeError {
        datum: word,
        expected: ObjectType::HashTable,
    });
    Err(ObjectError::TypeError)
}

fn decode_test(ctx: &ThreadContext, word: Word) -> Result<HashTest, ObjectError> {
    let name = match FunctionDesignator::try_from_word(ctx, word)? {
        FunctionDesignator::Function(function) => {
            function_name(ctx, Function::from_word(function.as_word()))?
        }
        FunctionDesignator::Symbol(symbol) => symbol.as_word(),
    };
    match symbol_text(ctx, name)?.to_ascii_uppercase().as_str() {
        "EQ" => Ok(HashTest::Eq),
        "EQL" => Ok(HashTest::Eql),
        "EQUAL" => Ok(HashTest::Equal),
        "EQUALP" => Ok(HashTest::Equalp),
        _ => Err(ObjectError::TypeError),
    }
}

fn decode_weakness(ctx: &ThreadContext, word: Word) -> Result<Weakness, ObjectError> {
    if word == Word::NIL {
        return Ok(Weakness::None);
    }
    match symbol_text(ctx, word)?.to_ascii_uppercase().as_str() {
        "KEY" => Ok(Weakness::Key),
        "VALUE" => Ok(Weakness::Value),
        "KEY-AND-VALUE" => Ok(Weakness::KeyAndValue),
        "KEY-OR-VALUE" => Ok(Weakness::KeyOrValue),
        _ => Err(ObjectError::TypeError),
    }
}

fn make_hash_table_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut rooted_args = args.as_slice().to_vec();
    let root_tokens = rooted_args
        .iter_mut()
        .map(|value| push_root(ctx, value))
        .collect::<Vec<_>>();
    let mut test = HashTest::Eql;
    let mut weak = Weakness::None;
    let mut size = Word::fixnum(8);
    let mut rehash_size = None;
    let mut rehash_threshold = None;
    let result = (|| {
        if !rooted_args.len().is_multiple_of(2) {
            return Err(ObjectError::TypeError);
        }
        for &[key, value] in rooted_args.as_chunks::<2>().0 {
            match symbol_text(ctx, key)?
                .to_ascii_uppercase()
                .trim_start_matches(':')
            {
                "TEST" => test = decode_test(ctx, value)?,
                "WEAKNESS" => weak = decode_weakness(ctx, value)?,
                "SIZE" => size = value,
                "REHASH-SIZE" => rehash_size = Some(value),
                "REHASH-THRESHOLD" => rehash_threshold = Some(value),
                // check-added-lines: allow(wildcard) unknown keyword names are rejected explicitly.
                _ => return Err(ObjectError::TypeError),
            }
        }
        Ok(new_with_options(
            ctx,
            runtime,
            test,
            weak,
            size,
            rehash_size,
            rehash_threshold,
        )?
        .as_word())
    })();
    let mut roots_valid = true;
    for token in root_tokens.into_iter().rev() {
        roots_valid = pop_root(ctx, token) && roots_valid;
    }
    if roots_valid {
        result
    } else {
        Err(ObjectError::Layout)
    }
}

fn gethash_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let key = args.required(0)?;
    let table = table(ctx, args.required(1)?)?;
    let default = args.get(2).unwrap_or(Word::NIL);
    let result = table.get(ctx, key)?;
    let (value, present) = result.map_or((default, nil()), |value| (value, truth()));
    values.set(&[value, present]);
    Ok(value)
}

/// `setf`-support: `(NCL-EXT::GETHASH-SET key table [default] value)`.
///
/// Inserts `value` under `key` and returns `value`, matching the argument
/// order produced by the `GETHASH` setf-expander (place arguments followed
/// by the new value). The `GETHASH` default is evaluated but unused.
fn gethash_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let key = args.required(0)?;
    let table = table(ctx, args.required(1)?)?;
    let value = args.get(3).map_or_else(|| args.required(2), Ok)?;
    table.insert(ctx, runtime, key, value)?;
    Ok(value)
}

fn remhash_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let table = table(ctx, args.required(1)?)?;
    Ok(
        if table.remove(ctx, runtime, args.required(0)?)?.is_some() {
            truth()
        } else {
            nil()
        },
    )
}

fn clrhash_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let word = args.required(0)?;
    let table = table(ctx, word)?;
    let mut keys = Vec::new();
    table.for_each_entry(ctx, |key, _| keys.push(key))?;
    for key in keys {
        table.remove(ctx, runtime, key)?;
    }
    Ok(word)
}

fn maphash_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut callback_word = args.required(0)?;
    let callback_token = push_root(ctx, &mut callback_word);
    let mut table_word = args.required(1)?;
    let table_token = push_root(ctx, &mut table_word);
    let result = (|| {
        FunctionDesignator::try_from_word(ctx, callback_word)?;
        let table = table(ctx, table_word)?;
        let mut entries = Vec::new();
        table.for_each_entry(ctx, |key, value| entries.push([key, value]))?;

        let mut entry_tokens = Vec::with_capacity(entries.len() * 2);
        for entry in &mut entries {
            entry_tokens.push(push_root(ctx, &mut entry[0]));
            entry_tokens.push(push_root(ctx, &mut entry[1]));
        }

        let result = (|| {
            for entry in &entries {
                let callback = FunctionDesignator::try_from_word(ctx, callback_word)?;
                let mut caller = BuiltinFunctionCaller;
                let mut values = MultipleValues::new();
                caller.call_function(
                    ctx,
                    runtime,
                    callback,
                    FunctionArguments::new(entry),
                    &mut values,
                )?;
            }
            Ok(nil())
        })();

        let roots_valid = entry_tokens.into_iter().rev().fold(true, |valid, token| {
            let popped = pop_root(ctx, token);
            valid && popped
        });
        if roots_valid {
            result
        } else {
            Err(ObjectError::Layout)
        }
    })();
    let table_popped = pop_root(ctx, table_token);
    let callback_popped = pop_root(ctx, callback_token);
    if !table_popped || !callback_popped {
        return Err(ObjectError::Layout);
    }
    result
}

fn hash_table_rehash_size_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let table = table(ctx, args.required(0)?)?;
    table.rehash_size(ctx)
}

fn hash_table_rehash_threshold_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let table = table(ctx, args.required(0)?)?;
    table.rehash_threshold(ctx)
}

fn hash_table_p_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if matches!(
            classify_object(ctx, args.required(0)?),
            ObjectRef::HashTable(_)
        ) {
            truth()
        } else {
            nil()
        },
    )
}

fn hash_table_count_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let count = table(ctx, args.required(0)?)?.count(ctx)?;
    Ok(Word::fixnum(
        i64::try_from(count).map_err(|_| ObjectError::TypeError)?,
    ))
}

fn hash_table_size_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let size = table(ctx, args.required(0)?)?.capacity(ctx)?;
    Ok(Word::fixnum(
        i64::try_from(size).map_err(|_| ObjectError::TypeError)?,
    ))
}

fn hash_table_test_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut table_word = args.required(0)?;
    let table_token = push_root(ctx, &mut table_word);
    let result = (|| {
        let name = match table(ctx, table_word)?.test(ctx)? {
            HashTest::Eq => "EQ",
            HashTest::Eql => "EQL",
            HashTest::Equal => "EQUAL",
            HashTest::Equalp => "EQUALP",
        };
        let package = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
    })();
    if !pop_root(ctx, table_token) {
        return Err(ObjectError::Layout);
    }
    result
}

fn sxhash_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let hash = similarity_hash(ctx, args.required(0)?)?;
    // Fixnums carry 63 signed bits, so the largest positive one has 62.
    let mask = u64::try_from(i64::MAX >> 1).map_err(|_| ObjectError::Layout)?;
    Ok(Word::fixnum((hash & mask).cast_signed()))
}

pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_one(
        runtime,
        ctx,
        "MAKE-HASH-TABLE",
        LambdaList::with_rest(&[], OPTIONS),
        make_hash_table_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "GETHASH",
        LambdaList::with_optional(&[KEY, TABLE], &[VALUE]),
        gethash_builtin,
    )?;
    register_one_ncl(
        runtime,
        ctx,
        "GETHASH-SET",
        LambdaList::with_optional(&[KEY, TABLE, VALUE], &[VALUE]),
        gethash_set_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "REMHASH",
        LambdaList::fixed(&[KEY, TABLE]),
        remhash_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "CLRHASH",
        LambdaList::fixed(&[TABLE]),
        clrhash_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "MAPHASH",
        LambdaList::fixed(&[CALLBACK, TABLE]),
        maphash_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-P",
        LambdaList::fixed(&[OBJECT]),
        hash_table_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-COUNT",
        LambdaList::fixed(&[TABLE]),
        hash_table_count_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-SIZE",
        LambdaList::fixed(&[TABLE]),
        hash_table_size_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-REHASH-SIZE",
        LambdaList::fixed(&[TABLE]),
        hash_table_rehash_size_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-REHASH-THRESHOLD",
        LambdaList::fixed(&[TABLE]),
        hash_table_rehash_threshold_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "HASH-TABLE-TEST",
        LambdaList::fixed(&[TABLE]),
        hash_table_test_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "SXHASH",
        LambdaList::fixed(&[OBJECT]),
        sxhash_builtin,
    )?;
    Ok(())
}
