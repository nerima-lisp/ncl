/// Records the cells of a sequence structure so that `:INCLUDE` can extend it.
const SEQUENCE_LAYOUT_KEY_NAME: &str = "%STRUCTURE-SEQUENCE-LAYOUT";

type DefstructSlotSpec<'a> = (
    ncl_object::Handle<'a, Word>,
    ncl_object::Handle<'a, Word>,
    bool,
);

/// Allocate one `#(name initform read-only)` descriptor per slot.
fn defstruct_descriptors<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    specs: &[DefstructSlotSpec<'a>],
) -> Result<Vec<ncl_object::Handle<'a, Word>>, ObjectError> {
    let mut descriptors = Vec::new();
    for (slot, initform, read_only) in specs {
        let values = scope.root_many(&[
            ncl_object::Local::from_word(scope.get(*slot).as_word()),
            ncl_object::Local::from_word(scope.get(*initform).as_word()),
            ncl_object::Local::from_word(if *read_only { Word::TRUE } else { Word::NIL }),
        ]);
        descriptors.push(scope.make_simple_vector(runtime, &values)?);
    }
    Ok(descriptors)
}

/// An included slot that is read-only stays read-only when overridden.
fn keep_inherited_read_only<'a>(
    scope: &ncl_object::Scope<'a>,
    inherited: &[Word],
    overrides: &mut [DefstructSlotSpec<'a>],
) -> Result<(), ObjectError> {
    for (slot, _, read_only) in overrides {
        let name = symbol_name_string(scope.context(), scope.get(*slot).as_word())?;
        for descriptor in inherited.iter().copied() {
            if !defstruct_is_slot_cell(scope.context(), descriptor) {
                continue;
            }
            let inherited_slot = ncl_object::simple_vector_ref(scope.context(), descriptor, 0)?;
            if symbol_name_string(scope.context(), inherited_slot)? == name
                && ncl_object::simple_vector_ref(scope.context(), descriptor, 2)? != Word::NIL
            {
                *read_only = true;
            }
        }
    }
    Ok(())
}

fn defstruct_slot_names(
    scope: &ncl_object::Scope<'_>,
    cells: &[Word],
) -> Result<Vec<String>, ObjectError> {
    let mut names = Vec::new();
    for cell in cells.iter().copied() {
        if defstruct_is_slot_cell(scope.context(), cell) {
            let slot = ncl_object::simple_vector_ref(scope.context(), cell, 0)?;
            names.push(symbol_name_string(scope.context(), slot)?);
        }
    }
    Ok(names)
}

/// Forget the sequence layout of a name redefined as a `STRUCTURE-OBJECT`.
fn clear_sequence_layout<'a>(
    scope: &mut ncl_object::Scope<'a>,
    runtime: &Runtime,
    name: ncl_object::Handle<'a, Word>,
) -> Result<(), ObjectError> {
    let key = scope.intern(runtime, "NCL", SEQUENCE_LAYOUT_KEY_NAME)?;
    if symbol_plist_property(scope, name, key)?.is_some() {
        let nil = scope.root(ncl_object::Local::from_word(Word::NIL));
        set_symbol_plist_property(scope, runtime, name, key, nil)?;
    }
    Ok(())
}

/// A `DEFSTRUCT` with `:TYPE`: a plain list or vector, with no class.
struct TypedDefstruct<'a> {
    name: ncl_object::Handle<'a, Word>,
    definition_package: String,
    conc_name: String,
    constructors: Vec<(Option<String>, Option<ncl_object::Handle<'a, Word>>)>,
    predicate: DefstructName,
    copier_name: Option<String>,
    representation: DefstructRepresentation<'a>,
    named: bool,
    initial_offset: usize,
    include: Option<ncl_object::Handle<'a, Word>>,
    slot_specs: Vec<DefstructSlotSpec<'a>>,
    include_overrides: Vec<DefstructSlotSpec<'a>>,
}

impl<'a> TypedDefstruct<'a> {
    fn expand(
        self,
        scope: &mut ncl_object::Scope<'a>,
        runtime: &Runtime,
    ) -> Result<ncl_object::Handle<'a, Word>, ObjectError> {
        let (access, element_type, kind, copy) = match self.representation {
            DefstructRepresentation::List => (DefstructAccess::List, None, "LIST", "COPY-LIST"),
            DefstructRepresentation::Vector(element_type) => (
                DefstructAccess::Vector,
                element_type,
                "VECTOR",
                "COPY-SEQ",
            ),
        };
        let kind = scope.intern(runtime, COMMON_LISP, kind)?;
        let key = scope.intern(runtime, "NCL", SEQUENCE_LAYOUT_KEY_NAME)?;
        let mut cells = self.inherited_cells(scope, runtime, kind, key)?;
        for _ in 0..self.initial_offset {
            cells.push(scope, ncl_object::Local::from_word(Word::NIL));
        }
        let name_index = cells.len();
        if self.named {
            macro_push_handle(scope, &mut cells, self.name);
        }
        for descriptor in defstruct_descriptors(scope, runtime, &self.slot_specs)? {
            macro_push_handle(scope, &mut cells, descriptor);
        }
        let mut layout = scope.root_many(&[]);
        macro_push_handle(scope, &mut layout, kind);
        for cell in cells.as_slice().iter().copied() {
            macro_push_handle(scope, &mut layout, cell);
        }
        let words = cells
            .as_slice()
            .iter()
            .map(|cell| scope.get(*cell).as_word())
            .collect::<Vec<_>>();
        let mut names = defstruct_slot_names(scope, &words)?;
        let count = names.len();
        names.sort();
        names.dedup();
        if names.len() != count {
            return Err(ObjectError::TypeError);
        }
        let layout = scope.make_list(runtime, &layout)?;

        let mut forms = scope.root_many(&[]);
        defstruct_constructors(
            scope,
            runtime,
            &self.definition_package,
            self.constructors,
            DefstructStorage {
                access,
                element_type,
            },
            &cells,
            &mut forms,
        )?;
        let name_text = symbol_name_string(scope.context(), scope.get(self.name).as_word())?;
        // Only a named sequence can be recognized, so only it has a predicate.
        let predicate_name = if self.named {
            self.predicate.resolve(|| format!("{name_text}-P"))
        } else if matches!(self.predicate, DefstructName::Named(_)) {
            return Err(ObjectError::TypeError);
        } else {
            None
        };
        if let Some(predicate_name) = predicate_name {
            let predicate = scope.intern(runtime, &self.definition_package, &predicate_name)?;
            let object = scope.intern(runtime, "NCL", "OBJECT")?;
            let body = Self::predicate_body(scope, runtime, access, object, self.name, name_index)?;
            let definition = defstruct_unary(predicate, object, body).build(scope, runtime)?;
            macro_push_handle(scope, &mut forms, definition);
        }
        if let Some(copier_name) = self.copier_name {
            let copier = scope.intern(runtime, &self.definition_package, &copier_name)?;
            let object = scope.intern(runtime, "NCL", "OBJECT")?;
            let body = Sexp::List(vec![Sexp::Cl(copy), Sexp::Atom(object)]);
            let definition = defstruct_unary(copier, object, body).build(scope, runtime)?;
            macro_push_handle(scope, &mut forms, definition);
        }
        defstruct_accessors(
            scope,
            runtime,
            &self.definition_package,
            &self.conc_name,
            access,
            &cells,
            &mut forms,
        )?;
        let quoted_name = quoted(scope, runtime, self.name)?;
        macro_push_handle(scope, &mut forms, quoted_name);
        let expansion = make_progn(scope, runtime, &forms)?;
        // Written last, so that a rejected definition keeps the previous layout.
        set_symbol_plist_property(scope, runtime, self.name, key, layout)?;
        Ok(expansion)
    }

    /// The included structure's cells, with the overridden slots replaced.
    fn inherited_cells(
        &self,
        scope: &mut ncl_object::Scope<'a>,
        runtime: &Runtime,
        kind: ncl_object::Handle<'a, Word>,
        key: ncl_object::Handle<'a, Word>,
    ) -> Result<ncl_object::HandleVec<'a, Word>, ObjectError> {
        let mut cells = scope.root_many(&[]);
        let Some(parent) = self.include else {
            return Ok(cells);
        };
        let layout = symbol_plist_property(scope, parent, key)?.ok_or(ObjectError::TypeError)?;
        if scope.get(layout).as_word() == Word::NIL {
            return Err(ObjectError::TypeError);
        }
        let layout = macro_list_to_handles(scope, layout)?;
        let (parent_kind, inherited) = layout
            .as_slice()
            .split_first()
            .ok_or(ObjectError::Layout)?;
        if scope.get(*parent_kind).as_word() != scope.get(kind).as_word() {
            return Err(ObjectError::TypeError);
        }
        let mut specs = self.include_overrides.clone();
        let words = inherited
            .iter()
            .map(|cell| scope.get(*cell).as_word())
            .collect::<Vec<_>>();
        let inherited_names = defstruct_slot_names(scope, &words)?;
        for (slot, _, _) in &specs {
            let name = symbol_name_string(scope.context(), scope.get(*slot).as_word())?;
            if !inherited_names.contains(&name) {
                return Err(ObjectError::TypeError);
            }
        }
        keep_inherited_read_only(scope, &words, &mut specs)?;
        let overrides = defstruct_descriptors(scope, runtime, &specs)?;
        for cell in inherited.iter().copied() {
            let word = scope.get(cell).as_word();
            let mut chosen = cell;
            if defstruct_is_slot_cell(scope.context(), word) {
                let slot = ncl_object::simple_vector_ref(scope.context(), word, 0)?;
                let slot_name = symbol_name_string(scope.context(), slot)?;
                for descriptor in overrides.iter().copied() {
                    let replacement = ncl_object::simple_vector_ref(
                        scope.context(),
                        scope.get(descriptor).as_word(),
                        0,
                    )?;
                    if symbol_name_string(scope.context(), replacement)? == slot_name {
                        chosen = descriptor;
                    }
                }
            }
            macro_push_handle(scope, &mut cells, chosen);
        }
        Ok(cells)
    }

    fn predicate_body(
        scope: &mut ncl_object::Scope<'a>,
        runtime: &Runtime,
        access: DefstructAccess,
        object: ncl_object::Handle<'a, Word>,
        name: ncl_object::Handle<'a, Word>,
        index: usize,
    ) -> Result<Sexp<'a>, ObjectError> {
        use Sexp::{Atom, Cl, List, Number};
        let quoted_name = List(vec![Cl("QUOTE"), Atom(name)]);
        if matches!(access, DefstructAccess::Vector) {
            return Ok(List(vec![
                Cl("AND"),
                List(vec![Cl("VECTORP"), Atom(object)]),
                List(vec![
                    Cl("<"),
                    Number(index),
                    List(vec![Cl("LENGTH"), Atom(object)]),
                ]),
                List(vec![
                    Cl("EQ"),
                    access.read(object, index),
                    quoted_name,
                ]),
            ]));
        }
        // NTH signals on an improper list, which a predicate must not.
        let tail = scope.intern(runtime, "NCL", "TAIL")?;
        let left = scope.intern(runtime, "NCL", "LEFT")?;
        Ok(List(vec![
            Cl("DO"),
            List(vec![
                List(vec![
                    Atom(tail),
                    Atom(object),
                    List(vec![Cl("CDR"), Atom(tail)]),
                ]),
                List(vec![
                    Atom(left),
                    Number(index),
                    List(vec![Cl("-"), Atom(left), Number(1)]),
                ]),
            ]),
            List(vec![
                List(vec![
                    Cl("OR"),
                    List(vec![Cl("ATOM"), Atom(tail)]),
                    List(vec![Cl("="), Atom(left), Number(0)]),
                ]),
                List(vec![
                    Cl("AND"),
                    List(vec![Cl("CONSP"), Atom(tail)]),
                    List(vec![
                        Cl("EQ"),
                        List(vec![Cl("CAR"), Atom(tail)]),
                        quoted_name,
                    ]),
                ]),
            ]),
        ]))
    }
}
