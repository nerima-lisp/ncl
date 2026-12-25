use ncl_object::HeapRootedWord;

fn class_is_subclass(
    ctx: &ThreadContext,
    actual: Word,
    expected: Word,
) -> Result<bool, ObjectError> {
    if actual == expected {
        return Ok(true);
    }
    let superclass = simple_vector_ref(ctx, actual, CLASS_DIRECT_SUPERCLASS)?;
    for parent in direct_superclasses(ctx, superclass)? {
        if class_is_subclass(ctx, parent, expected)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn typep_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let type_specifier = HeapRootedWord::new(ctx, args.required(1)?)?;
    let expanded = ncl_types::expand_deftype_specifier(ctx, runtime, type_specifier.get())?;
    let expanded = HeapRootedWord::new(ctx, expanded)?;
    Ok(
        if typep_with_class_designators(ctx, runtime, object.get(), expanded.get())? {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

fn typep_with_class_designators(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    type_specifier: Word,
) -> Result<bool, ObjectError> {
    if type_specifier == Word::NIL {
        return Ok(false);
    }
    if let Ok(layout) = ncl_object::structure_layout(ctx, object)
        && let Some(answer) = runtime.structure_type_by_layout(ctx, type_specifier, layout)
    {
        return Ok(answer);
    }
    if let Ok(expected) = class_designator(ctx, runtime, type_specifier) {
        let actual = class_of(ctx, runtime, object)?;
        if class_is_subclass(ctx, actual, expected)? {
            return Ok(true);
        }
    } else if matches!(classify_object(ctx, type_specifier), ObjectRef::Symbol(_))
        && symbol_name_string(ctx, type_specifier)? == "VALUES"
    {
        return Err(no_object_type(ctx, type_specifier));
    }
    if type_specifier.is_cons() {
        let operator = car(ctx, type_specifier)?;
        if matches!(classify_object(ctx, operator), ObjectRef::Symbol(_)) {
            let name = symbol_name_string(ctx, operator)?;
            if matches!(name.as_str(), "VALUES" | "FUNCTION") {
                return Err(no_object_type(ctx, type_specifier));
            }
            if matches!(name.as_str(), "AND" | "OR" | "NOT") {
                let forms = cdr(ctx, type_specifier)?;
                if name == "NOT" {
                    if !forms.is_cons() {
                        return Ok(false);
                    }
                    let form = car(ctx, forms)?;
                    if cdr(ctx, forms)? != Word::NIL {
                        return Ok(false);
                    }
                    return Ok(!typep_with_class_designators(ctx, runtime, object, form)?);
                }
                let conjunction = name == "AND";
                let object = HeapRootedWord::new(ctx, object)?;
                let mut forms = HeapRootedWord::new(ctx, forms)?;
                while forms.get() != Word::NIL {
                    if !forms.get().is_cons() {
                        return Ok(false);
                    }
                    let form = car(ctx, forms.get())?;
                    if typep_with_class_designators(ctx, runtime, object.get(), form)?
                        != conjunction
                    {
                        return Ok(!conjunction);
                    }
                    forms = HeapRootedWord::new(ctx, cdr(ctx, forms.get())?)?;
                }
                return Ok(conjunction);
            }
        }
    }
    let object = HeapRootedWord::new(ctx, object)?;
    match ncl_types::parse_type_specifier_with_runtime(ctx, runtime, type_specifier)
        .and_then(|specifier| ncl_types::typep(ctx, runtime, object.get(), &specifier))
    {
        Ok(matches) => Ok(matches),
        Err(error @ ncl_types::TypeError::CannotInvoke(_)) => Err(error.into()),
        Err(ncl_types::TypeError::Object(error)) => Err(error),
        Err(_) => Ok(false),
    }
}

/// CLHS TYPEP: `values`, and a list headed by `values` or `function`, declare
/// something other than what kind of object is present.
const fn no_object_type(ctx: &mut ThreadContext, type_specifier: Word) -> ObjectError {
    typed_error(
        ctx,
        ncl_object::LispError::TypeError {
            datum: type_specifier,
            expected: ObjectType::Symbol,
        },
    )
}

fn class_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = class_name(ctx, args.required(0)?)?;
    if !matches!(classify_object(ctx, name), ObjectRef::String(_)) {
        return Ok(name);
    }
    // The predefined classes keep their names as strings. Those of condition
    // classes from other packages stay strings.
    let text = string_word_to_string(ctx, name)?;
    let package = runtime
        .find_package(ctx, COMMON_LISP)
        .ok_or(ObjectError::Layout)?;
    let symbol = Package::from_word(package).find_symbol_by_name(ctx, &text)?;
    Ok(symbol.map_or(name, |(symbol, _)| symbol))
}
