/// A form to be allocated, so that generated code reads like its expansion.
enum Sexp<'a> {
    Atom(ncl_object::Handle<'a, Word>),
    /// A symbol of the `COMMON-LISP` package.
    Cl(&'static str),
    Number(usize),
    List(Vec<Self>),
}

impl<'a> Sexp<'a> {
    fn build(
        self,
        scope: &mut ncl_object::Scope<'a>,
        runtime: &Runtime,
    ) -> Result<ncl_object::Handle<'a, Word>, ObjectError> {
        match self {
            Self::Atom(handle) => Ok(handle),
            Self::Cl(name) => scope.intern(runtime, COMMON_LISP, name),
            Self::Number(number) => {
                let number = i64::try_from(number).map_err(|_| ObjectError::TypeError)?;
                Ok(scope.root(ncl_object::Local::from_word(Word::fixnum(number))))
            }
            Self::List(items) => {
                let mut handles = Vec::with_capacity(items.len());
                for item in items {
                    handles.push(item.build(scope, runtime)?);
                }
                make_form(scope, runtime, &handles)
            }
        }
    }
}

/// How the generated functions reach the cells of a structure.
#[derive(Clone, Copy)]
enum DefstructAccess {
    Layout(usize),
    List,
    Vector,
}

impl DefstructAccess {
    fn read(self, object: ncl_object::Handle<'_, Word>, index: usize) -> Sexp<'_> {
        let operands = match self {
            Self::Layout(layout) => vec![
                Sexp::Cl("%STRUCTURE-REF"),
                Sexp::Atom(object),
                Sexp::Number(index),
                Sexp::Number(layout),
            ],
            Self::List => vec![Sexp::Cl("NTH"), Sexp::Number(index), Sexp::Atom(object)],
            Self::Vector => vec![Sexp::Cl("AREF"), Sexp::Atom(object), Sexp::Number(index)],
        };
        Sexp::List(operands)
    }

    /// The `DEFSETF` body; `object` and `store` are unquoted variables.
    fn write<'a>(
        self,
        object: ncl_object::Handle<'a, Word>,
        store: ncl_object::Handle<'a, Word>,
        index: usize,
    ) -> Sexp<'a> {
        let unquoted = |value| Sexp::List(vec![Sexp::Cl("UNQUOTE"), Sexp::Atom(value)]);
        let place = match self {
            Self::Layout(layout) => {
                return Sexp::List(vec![
                    Sexp::Cl("%STRUCTURE-SET"),
                    unquoted(object),
                    Sexp::Number(index),
                    unquoted(store),
                    Sexp::Number(layout),
                ]);
            }
            Self::List => vec![Sexp::Cl("NTH"), Sexp::Number(index), unquoted(object)],
            Self::Vector => vec![Sexp::Cl("AREF"), unquoted(object), Sexp::Number(index)],
        };
        Sexp::List(vec![Sexp::Cl("SETF"), Sexp::List(place), unquoted(store)])
    }
}

/// `(defun name (object) body)`.
fn defstruct_unary<'a>(
    name: ncl_object::Handle<'a, Word>,
    object: ncl_object::Handle<'a, Word>,
    body: Sexp<'a>,
) -> Sexp<'a> {
    Sexp::List(vec![
        Sexp::Cl("DEFUN"),
        Sexp::Atom(name),
        Sexp::List(vec![Sexp::Atom(object)]),
        body,
    ])
}

fn defstruct_is_slot_cell(ctx: &ThreadContext, cell: Word) -> bool {
    matches!(
        ncl_object::classify_object(ctx, cell),
        ObjectRef::SimpleVector(_)
    )
}

/// The property of a structure name that lists the readers reaching its
/// instances, its own and the included ones, as `(reader cell-index)`.
const READERS_KEY_NAME: &str = "%STRUCTURE-READERS";

/// What names the accessors of one definition.
struct DefstructReaders<'a, 'n> {
    name: ncl_object::Handle<'a, Word>,
    include: Option<ncl_object::Handle<'a, Word>>,
    package: &'n str,
    conc_name: Option<&'n str>,
    access: DefstructAccess,
}

fn included_readers<'a>(
    scope: &mut ncl_object::Scope<'a>,
    include: Option<ncl_object::Handle<'a, Word>>,
    key: ncl_object::Handle<'a, Word>,
) -> Result<ncl_object::HandleVec<'a, Word>, ObjectError> {
    include
        .map_or(Ok(None), |include| symbol_plist_property(scope, include, key))
        .and_then(|found| {
            let nil = scope.root(ncl_object::Local::from_word(Word::NIL));
            let list = found.unwrap_or(nil);
            macro_list_to_handles(scope, list)
        })
}

/// Whether `entries` already give the cell at `index` the reader `accessor`.
fn has_reader<'a>(
    scope: &ncl_object::Scope<'a>,
    entries: &[ncl_object::Handle<'a, Word>],
    accessor: Word,
    index: usize,
) -> Result<bool, ObjectError> {
    let index = i64::try_from(index).ok().map(Word::fixnum);
    entries.iter().try_fold(false, |found, entry| {
        if found {
            return Ok(true);
        }
        let entry = scope.get(*entry).as_word();
        ncl_object::car(scope.context(), entry).and_then(|reader| {
            ncl_object::cdr(scope.context(), entry)
                .and_then(|rest| ncl_object::car(scope.context(), rest))
                .map(|position| reader == accessor && Some(position) == index)
        })
    })
}

/// Add `(accessor index)` to `record` and answer `true`, unless the included
/// structure's entries, the first `inherited` ones, already give it.
fn record_reader<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    record: &mut ncl_object::HandleVec<'a, Word>,
    inherited: usize,
    accessor: ncl_object::Handle<'a, Word>,
    index: usize,
) -> Result<bool, ObjectError> {
    let word = scope.get(accessor).as_word();
    has_reader(
        scope,
        record.as_slice().get(..inherited).unwrap_or_default(),
        word,
        index,
    )
    .and_then(|known| {
        if known {
            return Ok(false);
        }
        Sexp::List(vec![Sexp::Atom(accessor), Sexp::Number(index)])
            .build(scope, runtime)
            .map(|entry| {
                macro_push_handle(scope, record, entry);
                true
            })
    })
}

/// `(defsetf accessor (object) (store) ...)` for the cell at `index`.
fn defstruct_writer<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    accessor: ncl_object::Handle<'a, Word>,
    access: DefstructAccess,
    index: usize,
) -> Result<ncl_object::Handle<'a, Word>, ObjectError> {
    scope.intern(runtime, "NCL", "OBJECT").and_then(|object| {
        scope.intern(runtime, "NCL", "STORE").and_then(|store| {
            Sexp::List(vec![
                Sexp::Cl("DEFSETF"),
                Sexp::Atom(accessor),
                Sexp::List(vec![Sexp::Atom(object)]),
                Sexp::List(vec![Sexp::Atom(store)]),
                Sexp::List(vec![
                    Sexp::Cl("QUASIQUOTE"),
                    access.write(object, store, index),
                ]),
            ])
            .build(scope, runtime)
        })
    })
}

/// Emit each reader, and its `DEFSETF` unless the slot is read-only. An
/// inherited slot whose reader would have the name the included structure
/// gave it keeps that definition (CLHS `DEFSTRUCT`, `:CONC-NAME`).
fn defstruct_accessors<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    readers: &DefstructReaders<'a, '_>,
    cells: &ncl_object::HandleVec<'a, Word>,
    forms: &mut ncl_object::HandleVec<'a, Word>,
) -> Result<(), ObjectError> {
    let DefstructReaders {
        package,
        conc_name,
        access,
        ..
    } = *readers;
    let (key, mut record) = scope
        .intern(runtime, "NCL", READERS_KEY_NAME)
        .and_then(|key| {
            included_readers(scope, readers.include, key).map(|record| (key, record))
        })?;
    let inherited = record.as_slice().len();
    for (index, cell) in cells.as_slice().iter().copied().enumerate() {
        let descriptor = scope.get(cell).as_word();
        if !defstruct_is_slot_cell(scope.context(), descriptor) {
            continue;
        }
        let (read_only, slot) = ncl_object::simple_vector_ref(scope.context(), descriptor, 2)
            .and_then(|flag| {
                ncl_object::simple_vector_ref(scope.context(), descriptor, 0)
                    .map(|slot| (flag != Word::NIL, slot))
            })?;
        let accessor = if let Some(conc_name) = conc_name {
            let slot_name = symbol_name_string(scope.context(), slot)?;
            scope.intern(runtime, package, &format!("{conc_name}{slot_name}"))?
        } else {
            scope.root(ncl_object::Local::from_word(slot))
        };
        if !record_reader(scope, runtime, &mut record, inherited, accessor, index)? {
            continue;
        }
        push_unary(scope, runtime, forms, accessor, |_, object| {
            Ok(access.read(object, index))
        })?;
        if read_only {
            continue;
        }
        let writer = defstruct_writer(scope, runtime, accessor, access, index)?;
        macro_push_handle(scope, forms, writer);
    }
    scope.make_list(runtime, &record).and_then(|record| {
        set_symbol_plist_property(scope, runtime, readers.name, key, record)
    })
}

/// What a constructor allocates. A vector with an element type is specialized.
#[derive(Clone, Copy)]
struct DefstructStorage<'a> {
    access: DefstructAccess,
    element_type: Option<ncl_object::Handle<'a, Word>>,
}

/// The object a constructor returns, given one value form per cell. A cell
/// without a value is padding. A specialized vector is filled cell by cell,
/// because `NIL` padding need not satisfy its element type.
fn defstruct_allocation<'a>(
    storage: DefstructStorage<'a>,
    mut values: Vec<Option<Sexp<'a>>>,
    specialization: Option<[ncl_object::Handle<'a, Word>; 2]>,
) -> Sexp<'a> {
    if let Some((element_type, [element_key, vector])) = storage.element_type.zip(specialization) {
        let make = Sexp::List(vec![
            Sexp::Cl("MAKE-ARRAY"),
            Sexp::Number(values.len()),
            Sexp::Atom(element_key),
            Sexp::List(vec![Sexp::Cl("QUOTE"), Sexp::Atom(element_type)]),
        ]);
        let mut form = vec![
            Sexp::Cl("LET"),
            Sexp::List(vec![Sexp::List(vec![Sexp::Atom(vector), make])]),
        ];
        for (index, value) in values.into_iter().enumerate() {
            if let Some(value) = value {
                let place =
                    Sexp::List(vec![Sexp::Cl("AREF"), Sexp::Atom(vector), Sexp::Number(index)]);
                form.push(Sexp::List(vec![Sexp::Cl("SETF"), place, value]));
            }
        }
        form.push(Sexp::Atom(vector));
        return Sexp::List(form);
    }
    let head = match storage.access {
        DefstructAccess::Layout(layout) => {
            values.insert(0, Some(Sexp::Number(layout)));
            "%STRUCTURE-MAKE"
        }
        DefstructAccess::Vector => "VECTOR",
        DefstructAccess::List => "LIST",
    };
    let mut form = vec![Sexp::Cl(head)];
    form.extend(values.into_iter().map(|value| value.unwrap_or(Sexp::Cl("NIL"))));
    Sexp::List(form)
}

/// An `&OPTIONAL` or `&KEY` parameter of a BOA lambda list that names a slot
/// and has no default of its own takes the slot's initform (CLHS 3.4.6).
fn defstruct_boa_defaults<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    lambda: ncl_object::Handle<'a, Word>,
    cells: &ncl_object::HandleVec<'a, Word>,
) -> Result<ncl_object::Handle<'a, Word>, ObjectError> {
    let fields = macro_list_to_handles(scope, lambda)?;
    let mut items = Vec::new();
    let mut defaultable = false;
    for field in fields.iter().copied() {
        let value = scope.get(field).as_word();
        let keyword = if matches!(
            classify_object(scope.context(), value),
            ObjectRef::Symbol(_)
        ) {
            Some(symbol_name_string(scope.context(), value)?)
                .filter(|name| name.starts_with('&'))
        } else {
            None
        };
        if let Some(keyword) = keyword {
            defaultable = keyword == "&OPTIONAL" || keyword == "&KEY";
            items.push(Sexp::Atom(field));
            continue;
        }
        let mut item = Sexp::Atom(field);
        if defaultable && !defstruct_boa_has_value(scope, value)? {
            let specifier = if value.is_cons() {
                let first = ncl_object::car(scope.context(), value)?;
                scope.root(ncl_object::Local::from_word(first))
            } else {
                field
            };
            let word = scope.get(field).as_word();
            if let Some(parameter) = defstruct_boa_parameter(scope, word)? {
                let name = symbol_name_string(scope.context(), parameter)?;
                if let Some(initform) = defstruct_slot_initform(scope, cells, &name)? {
                    item = Sexp::List(vec![Sexp::Atom(specifier), Sexp::Atom(initform)]);
                }
            }
        }
        items.push(item);
    }
    Sexp::List(items).build(scope, runtime)
}

fn defstruct_slot_initform<'a>(
    scope: &mut ncl_object::Scope<'a>,
    cells: &ncl_object::HandleVec<'a, Word>,
    name: &str,
) -> Result<Option<ncl_object::Handle<'a, Word>>, ObjectError> {
    for cell in cells.as_slice().iter().copied() {
        let descriptor = scope.get(cell).as_word();
        if !defstruct_is_slot_cell(scope.context(), descriptor) {
            continue;
        }
        let slot = ncl_object::simple_vector_ref(scope.context(), descriptor, 0)?;
        if symbol_name_string(scope.context(), slot)? == name {
            let initform = ncl_object::simple_vector_ref(scope.context(), descriptor, 1)?;
            return Ok(Some(scope.root(ncl_object::Local::from_word(initform))));
        }
    }
    Ok(None)
}

/// A constructor's name and, for a BOA constructor, its lambda list.
type DefstructConstructor<'a> = (
    ncl_object::Handle<'a, Word>,
    Option<ncl_object::Handle<'a, Word>>,
);

/// Name each constructor the options ask for.
fn defstruct_constructor_names<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    package: &str,
    struct_name: &str,
    constructors: Vec<(DefstructName<'a>, Option<ncl_object::Handle<'a, Word>>)>,
) -> Result<Vec<DefstructConstructor<'a>>, ObjectError> {
    let mut named = Vec::new();
    for (name, boa_lambda) in constructors {
        let default = || format!("MAKE-{struct_name}");
        if let Some(name) = name.resolve(scope, runtime, package, default)? {
            named.push((name, boa_lambda));
        }
    }
    Ok(named)
}

/// Emit the constructors. A cell holds a slot descriptor, the structure name
/// of a `:NAMED` sequence, or `NIL` padding.
fn defstruct_constructors<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    constructors: Vec<DefstructConstructor<'a>>,
    storage: DefstructStorage<'a>,
    cells: &ncl_object::HandleVec<'a, Word>,
    forms: &mut ncl_object::HandleVec<'a, Word>,
) -> Result<(), ObjectError> {
    for (constructor, boa_lambda) in constructors {
        let mut keyword_variables = Vec::new();
        let lambda_form = if let Some(boa_lambda) = boa_lambda {
            defstruct_boa_defaults(scope, runtime, boa_lambda, cells)?
        } else {
            let key_marker = scope.intern(runtime, COMMON_LISP, "&KEY")?;
            let mut lambda = vec![Sexp::Atom(key_marker)];
            for cell in cells.as_slice().iter().copied() {
                let descriptor = scope.get(cell).as_word();
                if !defstruct_is_slot_cell(scope.context(), descriptor) {
                    keyword_variables.push(None);
                    continue;
                }
                let slot = ncl_object::simple_vector_ref(scope.context(), descriptor, 0)?;
                let initform = ncl_object::simple_vector_ref(scope.context(), descriptor, 1)?;
                let slot = scope.root(ncl_object::Local::from_word(slot));
                let initform = scope.root(ncl_object::Local::from_word(initform));
                let (variable, binding) =
                    defstruct_keyword_binding(scope, runtime, slot, initform)?;
                keyword_variables.push(Some(variable));
                lambda.push(Sexp::Atom(binding));
            }
            Sexp::List(lambda).build(scope, runtime)?
        };
        let parameters = if boa_lambda.is_some() {
            let lambda_word = scope.get(lambda_form).as_word();
            defstruct_boa_slot_parameters(scope, lambda_word)?
        } else {
            Vec::new()
        };
        let mut values = Vec::new();
        for (index, cell) in cells.as_slice().iter().copied().enumerate() {
            let word = scope.get(cell).as_word();
            if !defstruct_is_slot_cell(scope.context(), word) {
                values.push(
                    (word != Word::NIL)
                        .then(|| Sexp::List(vec![Sexp::Cl("QUOTE"), Sexp::Atom(cell)])),
                );
                continue;
            }
            let value = if let Some(variable) = keyword_variables.get(index).copied().flatten() {
                variable
            } else {
                let slot = ncl_object::simple_vector_ref(scope.context(), word, 0)?;
                let slot_name = symbol_name_string(scope.context(), slot)?;
                if let Some((_, value)) = parameters.iter().find(|(name, _)| name == &slot_name) {
                    *value
                } else {
                    let descriptor = scope.get(cell).as_word();
                    let initform =
                        ncl_object::simple_vector_ref(scope.context(), descriptor, 1)?;
                    scope.root(ncl_object::Local::from_word(initform))
                }
            };
            values.push(Some(Sexp::Atom(value)));
        }
        let specialization = if storage.element_type.is_some() {
            Some([
                scope.intern(runtime, "KEYWORD", "ELEMENT-TYPE")?,
                scope.intern(runtime, "NCL", "VECTOR")?,
            ])
        } else {
            None
        };
        let definition = Sexp::List(vec![
            Sexp::Cl("DEFUN"),
            Sexp::Atom(constructor),
            Sexp::Atom(lambda_form),
            defstruct_allocation(storage, values, specialization),
        ]);
        let definition = definition.build(scope, runtime)?;
        macro_push_handle(scope, forms, definition);
    }
    Ok(())
}
