use super::{get_property, plist_property, set_plist_property, set_property};
use crate::form::{elements, list, symbol};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::typed::{ConditionErrorData, LispError};
use ncl_object::{
    BuiltinArgs, FunctionObject, Handle, Local, ObjectError, ObjectRef, Package, Runtime, Scope,
    ThreadContext, Word, classify_object, symbol_function, symbol_name,
};

/// The property that maps the documentation types of a symbol to its strings.
const NAME_STRINGS: &str = "NCL::DOCUMENTATION";
/// The same map for the function name `(setf symbol)`.
const SETF_NAME_STRINGS: &str = "NCL::SETF-DOCUMENTATION";
/// The symbol whose property of the same name holds the strings of functions,
/// classes, and methods in a weak table keyed by the object.
const OBJECT_STRINGS: &str = "NCL::OBJECT-DOCUMENTATION";

/// The type of an argument that DOCUMENTATION has no method for.
const DOCUMENTED: &[&str] = &["OR", "SYMBOL", "FUNCTION", "PACKAGE", "CLASS", "METHOD"];
/// The documentation types that a function accepts.
const FUNCTION_TYPES: &[&str] = &["MEMBER", "T", "FUNCTION"];
/// The documentation types that a class accepts.
const CLASS_TYPES: &[&str] = &["MEMBER", "T", "TYPE"];
/// The documentation types that a method or package accepts.
const ONLY_T: &[&str] = &["MEMBER", "T"];
/// The documentation types that a `(setf symbol)` name accepts.
const SETF_NAME_TYPES: &[&str] = &["MEMBER", "FUNCTION", "COMPILER-MACRO"];
/// The documentation types, other than `T`, that select an object or a rule.
const SELECTING_TYPES: &[&str] = &["FUNCTION", "TYPE", "COMPILER-MACRO", "SETF"];
/// The classes of metaobjects with the documentation types that they accept.
const METAOBJECT_TYPES: &[(&str, &[&str])] = &[("CLASS", CLASS_TYPES), ("METHOD", ONLY_T)];

/// What a documentation string belongs to.
enum Subject<'scope> {
    Package(Package),
    /// A function, class, or method. Every documentation type that the object
    /// accepts reads the same string.
    Object(Handle<'scope>),
    /// A name with the property that holds its strings. The function or class
    /// that it denotes has the more recent string when both have one.
    Name {
        name: Handle<'scope>,
        property: &'static str,
        object: Option<Handle<'scope>>,
        /// Whether the documentation type is SETF, which DEFSETF also records.
        is_setf_type: bool,
    },
}

fn root<'scope>(scope: &mut Scope<'scope>, word: Word) -> Handle<'scope> {
    scope.root(Local::from_word(word))
}

fn word<'scope>(scope: &Scope<'scope>, handle: Handle<'scope>) -> Word {
    scope.get(handle).as_word()
}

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

/// Record a type error on `datum`. `expected` lists the symbols of a compound
/// type specifier.
fn reject<'scope, T>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    datum: Handle<'scope>,
    expected: &[&str],
) -> Result<T, ObjectError> {
    let mut parts = Vec::new();
    for name in expected {
        let part = if *name == "T" {
            Word::TRUE
        } else {
            symbol(scope.context_mut(), runtime, name)?
        };
        parts.push(root(scope, part));
    }
    let parts: Vec<Word> = parts.into_iter().map(|part| word(scope, part)).collect();
    let expected_type = list(scope.context_mut(), runtime, &parts)?;
    let datum = word(scope, datum);
    scope
        .context_mut()
        .set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
            datum,
            expected_type,
        }));
    Err(ObjectError::TypeError)
}

/// The name of a documentation type that selects a meaning here, or `""` for
/// any other type.
fn doc_type<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    kind: Handle<'scope>,
) -> Result<&'static str, ObjectError> {
    if word(scope, kind) == Word::TRUE {
        return Ok("T");
    }
    for name in SELECTING_TYPES {
        if symbol(scope.context_mut(), runtime, name)? == word(scope, kind) {
            return Ok(name);
        }
    }
    Ok("")
}

/// Call a `COMMON-LISP` function that another crate defines, or return `NIL`
/// when this runtime does not define it.
fn call_common_lisp<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: &str,
    args: &[Handle<'scope>],
) -> Result<Word, ObjectError> {
    let Some(function) = runtime
        .function(scope.context_mut(), "COMMON-LISP", name)
        .and_then(|function| FunctionObject::try_from(function).ok())
    else {
        return Ok(Word::NIL);
    };
    let args: Vec<Word> = args.iter().map(|arg| word(scope, *arg)).collect();
    runtime.call_builtin(scope.context_mut(), function, &args)
}

/// Whether `name` denotes the `class` that FIND-CLASS returned for it.
/// FIND-CLASS compares the text of a symbol without its package, so it also
/// answers for a symbol of another package that shares the text, and it answers
/// NIL with the class NULL. A name with another text was registered with
/// `(SETF FIND-CLASS)`.
fn denotes_class<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope>,
    name: Handle<'scope>,
) -> Result<bool, ObjectError> {
    if word(scope, name) == Word::NIL {
        return Ok(false);
    }
    let proper = call_common_lisp(scope, runtime, "CLASS-NAME", &[class])?;
    let ctx = scope.context();
    let is_string = matches!(classify_object(ctx, proper), ObjectRef::String(_));
    let proper_text = if is_string {
        proper
    } else {
        symbol_name(ctx, proper)?
    };
    let text = symbol_name(ctx, word(scope, name))?;
    let text = ncl_arrays::string_text(ctx, text)?;
    if ncl_arrays::string_text(ctx, proper_text)? != text {
        return Ok(true);
    }
    if !is_string {
        return Ok(proper == word(scope, name));
    }
    let text: String = text.into_iter().flatten().collect();
    let package = runtime.ensure_package(scope.context_mut(), "COMMON-LISP")?;
    let standard = Package::from_word(package).find_symbol_by_name(scope.context_mut(), &text)?;
    Ok(standard.is_none_or(|(symbol, _)| symbol == word(scope, name)))
}

fn named_function<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    base: Handle<'scope>,
    is_setf: bool,
) -> Result<Option<Handle<'scope>>, ObjectError> {
    let base = word(scope, base);
    let function = if is_setf {
        runtime.setf_function(scope.context_mut(), base)?
    } else {
        Some(symbol_function(scope.context(), base)?)
    };
    Ok(function
        .filter(|function| FunctionObject::try_from(*function).is_ok())
        .map(|function| root(scope, function)))
}

fn named_class<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: Handle<'scope>,
) -> Result<Option<Handle<'scope>>, ObjectError> {
    let no_error = root(scope, Word::NIL);
    let class = call_common_lisp(scope, runtime, "FIND-CLASS", &[name, no_error])?;
    let class = root(scope, class);
    let is_named = word(scope, class) != Word::NIL && denotes_class(scope, runtime, class, name)?;
    Ok(is_named.then_some(class))
}

fn name_subject<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: Handle<'scope>,
    kind: Handle<'scope>,
    doc_type: &str,
) -> Result<Subject<'scope>, ObjectError> {
    let base = word(scope, name);
    let Ok((base, is_setf)) = ncl_object::function_name_base(scope.context_mut(), runtime, base)
    else {
        return reject(scope, runtime, name, DOCUMENTED);
    };
    let base = root(scope, base);
    if is_setf && !SETF_NAME_TYPES.contains(&doc_type) {
        return reject(scope, runtime, kind, SETF_NAME_TYPES);
    }
    let object = match doc_type {
        "FUNCTION" => named_function(scope, runtime, base, is_setf)?,
        "TYPE" => named_class(scope, runtime, base)?,
        _ => None, // check-added-lines: allow(wildcard) the other types name no object.
    };
    Ok(Subject::Name {
        name: base,
        property: if is_setf {
            SETF_NAME_STRINGS
        } else {
            NAME_STRINGS
        },
        object,
        is_setf_type: doc_type == "SETF",
    })
}

/// The documentation types that a function, class, or method accepts.
fn object_types<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    object: Handle<'scope>,
) -> Result<Option<&'static [&'static str]>, ObjectError> {
    if matches!(
        classify_object(scope.context(), word(scope, object)),
        ObjectRef::Function(_) | ObjectRef::Closure(_)
    ) {
        return Ok(Some(FUNCTION_TYPES));
    }
    for (class, types) in METAOBJECT_TYPES {
        let class = symbol(scope.context_mut(), runtime, class)?;
        let class = root(scope, class);
        if call_common_lisp(scope, runtime, "TYPEP", &[object, class])? != Word::NIL {
            return Ok(Some(types));
        }
    }
    Ok(None)
}

/// Resolve the first two arguments of DOCUMENTATION to the owner of the string.
fn subject<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    object: Handle<'scope>,
    kind: Handle<'scope>,
) -> Result<Subject<'scope>, ObjectError> {
    let doc_type = doc_type(scope, runtime, kind)?;
    let class = classify_object(scope.context(), word(scope, object));
    if matches!(class, ObjectRef::Symbol(_) | ObjectRef::Cons(_)) {
        return name_subject(scope, runtime, object, kind, doc_type);
    }
    let is_package = matches!(class, ObjectRef::Package(_));
    let types = if is_package {
        Some(ONLY_T)
    } else {
        object_types(scope, runtime, object)?
    };
    match types {
        Some(types) if !types.contains(&doc_type) => reject(scope, runtime, kind, types),
        Some(_) if is_package => Ok(Subject::Package(Package::from_word(word(scope, object)))),
        Some(_) => Ok(Subject::Object(object)),
        None => reject(scope, runtime, object, DOCUMENTED),
    }
}

/// The table of object strings, which the first use creates.
fn object_strings(scope: &mut Scope<'_>, runtime: &Runtime) -> Result<HashTable, ObjectError> {
    let holder = symbol(scope.context_mut(), runtime, OBJECT_STRINGS)?;
    let holder = root(scope, holder);
    let table = get_property(scope.context(), word(scope, holder), word(scope, holder))?;
    if matches!(
        classify_object(scope.context(), table),
        ObjectRef::HashTable(_)
    ) {
        return Ok(HashTable::from_word(table));
    }
    let table = HashTable::new(scope.context_mut(), runtime, HashTest::Eq, Weakness::Key)?;
    let table = root(scope, table.as_word());
    let (holder, value) = (word(scope, holder), word(scope, table));
    set_property(scope.context_mut(), runtime, holder, holder, value)?;
    Ok(HashTable::from_word(word(scope, table)))
}

fn object_string<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    object: Handle<'scope>,
) -> Result<Option<Word>, ObjectError> {
    let table = object_strings(scope, runtime)?;
    let object = word(scope, object);
    table.get(scope.context_mut(), object)
}

fn set_object_string<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    object: Handle<'scope>,
    value: Handle<'scope>,
) -> Result<(), ObjectError> {
    let table = object_strings(scope, runtime)?;
    let (object, value) = (word(scope, object), word(scope, value));
    table.insert(scope.context_mut(), runtime, object, value)
}

fn name_string<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: Handle<'scope>,
    property: &str,
    kind: Handle<'scope>,
) -> Result<Option<Word>, ObjectError> {
    let property = symbol(scope.context_mut(), runtime, property)?;
    let strings = get_property(scope.context(), word(scope, name), property)?;
    plist_property(scope.context(), strings, word(scope, kind))
}

fn set_name_string<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: Handle<'scope>,
    property: &str,
    kind: Handle<'scope>,
    value: Handle<'scope>,
) -> Result<(), ObjectError> {
    let property = symbol(scope.context_mut(), runtime, property)?;
    let property = root(scope, property);
    let strings = get_property(scope.context(), word(scope, name), word(scope, property))?;
    let (kind, value) = (word(scope, kind), word(scope, value));
    let strings = set_plist_property(scope.context_mut(), runtime, strings, kind, value)?;
    let (name, property) = (word(scope, name), word(scope, property));
    set_property(scope.context_mut(), runtime, name, property, strings)
}

pub(super) fn documentation_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let scope = &mut Scope::new(ctx);
    let object = root(scope, args.required(0)?);
    let kind = root(scope, args.required(1)?);
    let (name, property, object, is_setf_type) = match subject(scope, runtime, object, kind)? {
        Subject::Package(package) => return package.documentation(scope.context()),
        Subject::Object(object) => {
            let documentation = object_string(scope, runtime, object)?;
            return Ok(documentation.unwrap_or(Word::NIL));
        }
        Subject::Name {
            name,
            property,
            object,
            is_setf_type,
        } => (name, property, object, is_setf_type),
    };
    if let Some(object) = object
        && let Some(documentation) = object_string(scope, runtime, object)?
    {
        return Ok(documentation);
    }
    if let Some(documentation) = name_string(scope, runtime, name, property, kind)? {
        return Ok(documentation);
    }
    if is_setf_type {
        let name = word(scope, name);
        defsetf_documentation(scope.context_mut(), runtime, name)
    } else {
        Ok(Word::NIL)
    }
}

pub(super) fn set_documentation_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let scope = &mut Scope::new(ctx);
    let object = root(scope, args.required(0)?);
    let kind = root(scope, args.required(1)?);
    let value = root(scope, args.required(2)?);
    if word(scope, value) != Word::NIL
        && !matches!(
            classify_object(scope.context(), word(scope, value)),
            ObjectRef::String(_)
        )
    {
        return reject(scope, runtime, value, &["OR", "NULL", "STRING"]);
    }
    match subject(scope, runtime, object, kind)? {
        Subject::Package(package) => {
            let documentation = word(scope, value);
            package.set_documentation(scope.context_mut(), documentation)?;
        }
        Subject::Object(object) => set_object_string(scope, runtime, object, value)?,
        Subject::Name {
            name,
            property,
            object,
            is_setf_type: _,
        } => {
            set_name_string(scope, runtime, name, property, kind, value)?;
            if let Some(object) = object {
                set_object_string(scope, runtime, object, value)?;
            }
        }
    }
    Ok(word(scope, value))
}
