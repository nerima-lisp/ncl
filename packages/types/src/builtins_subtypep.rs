fn subtypep_with_class_graph(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sub: &TypeSpecifier,
    sup: &TypeSpecifier,
) -> Result<(bool, bool), crate::TypeError> {
    if sub == sup {
        return Ok((true, true));
    }
    if let Some(answer) = class_within_atom(ctx, runtime, sub, sup)? {
        return Ok(answer);
    }
    // Every function is compiled, so the two names hold the same objects.
    let sup_name = if *sup == TypeSpecifier::Named(NamedType::CompiledFunction) {
        Some("FUNCTION")
    } else {
        class_name_for_type(sup)
    };
    if let (Some(sub_name), Some(sup_name)) = (class_name_for_type(sub), sup_name)
        && let (Some(sub_class), Some(sup_class)) = (
            registered_class_descriptor(ctx, runtime, sub_name)?,
            registered_class_descriptor(ctx, runtime, sup_name)?,
        )
    {
        if class_is_subclass(ctx, sub_class, sup_class)? {
            return Ok((true, true));
        }
        // A structure class includes only classes that already exist, so the
        // class graph settles its relation to every other class.
        if (matches!(sub, TypeSpecifier::Class(_)) && matches!(sup, TypeSpecifier::Class(_)))
            || either_is_structure_class(ctx, runtime, sub_class, sup_class)?
        {
            return Ok((false, true));
        }
    }
    // Only the class graph needs the operands taken apart; the set model
    // decides every other compound form as a whole.
    if !names_class(sub) && !names_class(sup) {
        return subtypep(sub, sup);
    }
    match (sub, sup) {
        (TypeSpecifier::Or(subs), sup) => {
            let mut all_reported_subtypes = true;
            let mut definite = true;
            for sub in subs {
                let (is_sub, is_definite) = subtypep_with_class_graph(ctx, runtime, sub, sup)?;
                if !is_sub {
                    all_reported_subtypes = false;
                    if is_definite {
                        return Ok((false, true));
                    }
                }
                definite &= is_definite;
            }
            Ok((all_reported_subtypes, definite))
        }
        (sub, TypeSpecifier::Or(sups)) => {
            let mut every_no_is_definite = true;
            for sup in sups {
                let answer = subtypep_with_class_graph(ctx, runtime, sub, sup)?;
                if answer == (true, true) {
                    return Ok(answer);
                }
                every_no_is_definite &= answer == (false, true);
            }
            // The members may cover `sub` together without any one doing so.
            let whole = subtypep(sub, &TypeSpecifier::Or(sups.clone()))?;
            if whole.1 {
                return Ok(whole);
            }
            // Only for classes does "in none of them" mean "not in the union".
            let classes = std::iter::once(sub)
                .chain(sups)
                .all(|spec| matches!(spec, TypeSpecifier::Class(_)));
            Ok((false, classes && every_no_is_definite))
        }
        (TypeSpecifier::And(subs), sup) => {
            let mut reported_subtype = false;
            for sub in subs {
                let (is_sub, is_definite) = subtypep_with_class_graph(ctx, runtime, sub, sup)?;
                if is_sub {
                    if is_definite {
                        return Ok((true, true));
                    }
                    reported_subtype = true;
                }
            }
            Ok((reported_subtype, false))
        }
        (sub, TypeSpecifier::And(sups)) => {
            let mut all_reported_subtypes = true;
            let mut definite = true;
            for sup in sups {
                let (is_sub, is_definite) = subtypep_with_class_graph(ctx, runtime, sub, sup)?;
                if !is_sub {
                    all_reported_subtypes = false;
                    if is_definite {
                        return Ok((false, true));
                    }
                }
                definite &= is_definite;
            }
            Ok((all_reported_subtypes, definite))
        }
        _ => subtypep(sub, sup), // check-added-lines: allow(wildcard) other forms use the general subtype relation
    }
}

/// `ATOM` names no class, but a class holds a cons only when it is `CONS` or
/// one of its superclasses. `None` leaves every other pair to the caller.
fn class_within_atom(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sub: &TypeSpecifier,
    sup: &TypeSpecifier,
) -> Result<Option<(bool, bool)>, ObjectError> {
    if !matches!(sup, TypeSpecifier::Named(NamedType::Atom))
        || matches!(sub, TypeSpecifier::Named(_))
    {
        return Ok(None);
    }
    let Some(name) = class_name_for_type(sub) else {
        return Ok(None);
    };
    let (Some(class), Some(cons)) = (
        registered_class_descriptor(ctx, runtime, name)?,
        registered_class_descriptor(ctx, runtime, "CONS")?,
    ) else {
        return Ok(None);
    };
    Ok(Some((!class_is_subclass(ctx, cons, class)?, true)))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only the logical operators carry classes into the class graph."
)]
fn names_class(spec: &TypeSpecifier) -> bool {
    match spec {
        TypeSpecifier::Class(_) => true,
        TypeSpecifier::Or(specs) | TypeSpecifier::And(specs) => specs.iter().any(names_class),
        _ => false, // check-added-lines: allow(wildcard) other forms name no class operand
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only a single class or named type has one class name; compound forms do not."
)]
fn class_name_for_type(spec: &TypeSpecifier) -> Option<&str> {
    match spec {
        TypeSpecifier::Class(name) => Some(name),
        TypeSpecifier::Named(named) => Some(match named {
            NamedType::T => "T",
            NamedType::Symbol => "SYMBOL",
            NamedType::Package => "PACKAGE",
            NamedType::Function => "FUNCTION",
            NamedType::CompiledFunction => "COMPILED-FUNCTION",
            NamedType::Cons => "CONS",
            NamedType::List => "LIST",
            NamedType::Null => "NULL",
            NamedType::Number => "NUMBER",
            NamedType::Real => "REAL",
            NamedType::Rational => "RATIONAL",
            NamedType::Integer => "INTEGER",
            NamedType::Fixnum => "FIXNUM",
            NamedType::Bignum => "BIGNUM",
            NamedType::Ratio => "RATIO",
            NamedType::Float => "FLOAT",
            NamedType::ShortFloat => "SHORT-FLOAT",
            NamedType::SingleFloat => "SINGLE-FLOAT",
            NamedType::DoubleFloat => "DOUBLE-FLOAT",
            NamedType::LongFloat => "LONG-FLOAT",
            NamedType::Complex => "COMPLEX",
            NamedType::Character => "CHARACTER",
            NamedType::BaseChar => "BASE-CHAR",
            NamedType::Bit => "BIT",
            NamedType::StandardChar => "STANDARD-CHAR",
            NamedType::ExtendedChar => "EXTENDED-CHAR",
            NamedType::String => "STRING",
            NamedType::BaseString => "BASE-STRING",
            NamedType::SimpleString => "SIMPLE-STRING",
            NamedType::SimpleBaseString => "SIMPLE-BASE-STRING",
            NamedType::BitVector => "BIT-VECTOR",
            NamedType::SimpleBitVector => "SIMPLE-BIT-VECTOR",
            NamedType::Vector => "VECTOR",
            NamedType::SimpleVector => "SIMPLE-VECTOR",
            NamedType::Array => "ARRAY",
            NamedType::SimpleArray => "SIMPLE-ARRAY",
            NamedType::Sequence => "SEQUENCE",
            NamedType::HashTable => "HASH-TABLE",
            NamedType::Stream => "STREAM",
            NamedType::RandomState => "RANDOM-STATE",
            NamedType::Restart => "RESTART",
            NamedType::Structure => "STRUCTURE-OBJECT",
            NamedType::Nil
            | NamedType::Boolean
            | NamedType::Keyword
            | NamedType::Atom
            | NamedType::ValuesType => return None,
        }),
        TypeSpecifier::Deftype { name, args } if args.is_empty() => Some(name),
        _ => None, // check-added-lines: allow(wildcard) compound type forms have no single class name
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Class descriptors are usable only when their names are symbols or strings."
)]
fn registered_class_descriptor(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Option<Word>, ObjectError> {
    let Some(class) = runtime.class(ctx, name) else {
        return Ok(None);
    };
    // check-added-lines: allow(unbound) ownership registers placeholders before CLOS
    if class == Word::UNBOUND || class == Word::fixnum(1) {
        return Ok(None);
    }
    if !matches!(classify_object(ctx, class), ObjectRef::SimpleVector(_))
        || simple_vector_length(ctx, class)? < 3
    {
        return Ok(None);
    }
    // The registry entry is what makes `name` denote the class: an alias made by
    // (SETF FIND-CLASS) need not match the name stored in the descriptor.
    let name_word = simple_vector_ref(ctx, class, 0)?;
    match classify_object(ctx, name_word) {
        ObjectRef::Symbol(_) | ObjectRef::String(_) => Ok(Some(class)),
        _ => Ok(None), // check-added-lines: allow(wildcard) class names must be symbols or strings
    }
}

fn either_is_structure_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
) -> Result<bool, ObjectError> {
    Ok(is_structure_class(ctx, runtime, first)? || is_structure_class(ctx, runtime, second)?)
}

fn is_structure_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
) -> Result<bool, ObjectError> {
    let Some(structure_object) = registered_class_descriptor(ctx, runtime, "STRUCTURE-OBJECT")?
    else {
        return Ok(false);
    };
    class_is_subclass(ctx, class, structure_object)
}

fn class_is_subclass(
    ctx: &ThreadContext,
    class: Word,
    expected: Word,
) -> Result<bool, ObjectError> {
    let mut pending = vec![class];
    let mut visited = Vec::new();
    while let Some(current) = pending.pop() {
        if current == expected {
            return Ok(true);
        }
        if visited.contains(&current) {
            continue;
        }
        visited.push(current);
        let direct = simple_vector_ref(ctx, current, 1)?;
        if direct == Word::NIL {
            continue;
        }
        if direct.is_cons() {
            let mut rest = direct;
            while rest != Word::NIL {
                if !rest.is_cons() {
                    return Err(ObjectError::Layout);
                }
                pending.push(car(ctx, rest)?);
                rest = cdr(ctx, rest)?;
            }
        } else {
            pending.push(direct);
        }
    }
    Ok(false)
}
