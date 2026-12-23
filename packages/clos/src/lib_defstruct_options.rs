/// Whether a generated DEFSTRUCT function keeps its default name, is omitted,
/// or was renamed.
enum DefstructName {
    Default,
    Disabled,
    Named(String),
}

impl DefstructName {
    fn resolve(self, default: impl FnOnce() -> String) -> Option<String> {
        match self {
            Self::Default => Some(default()),
            Self::Disabled => None,
            Self::Named(name) => Some(name),
        }
    }
}

/// The `:TYPE` of a structure represented as a sequence.
#[derive(Clone, Copy)]
enum DefstructRepresentation<'a> {
    List,
    /// The element type is absent for a general vector.
    Vector(Option<ncl_object::Handle<'a, Word>>),
}

struct DefstructOptions<'a> {
    include: Option<ncl_object::Handle<'a, Word>>,
    include_overrides: Vec<(
        ncl_object::Handle<'a, Word>,
        ncl_object::Handle<'a, Word>,
        bool,
    )>,
    conc_name: String,
    constructors: Vec<(Option<String>, Option<ncl_object::Handle<'a, Word>>)>,
    constructor_specified: bool,
    predicate: DefstructName,
    copier: DefstructName,
    print_function: Option<ncl_object::Handle<'a, Word>>,
    representation: Option<DefstructRepresentation<'a>>,
    named: bool,
    initial_offset: usize,
}

impl<'a> DefstructOptions<'a> {
    fn new(struct_name: &str) -> Self {
        Self {
            include: None,
            include_overrides: Vec::new(),
            conc_name: format!("{struct_name}-"),
            constructors: Vec::new(),
            constructor_specified: false,
            predicate: DefstructName::Default,
            copier: DefstructName::Default,
            print_function: None,
            representation: None,
            named: false,
            initial_offset: 0,
        }
    }

    /// Apply one option given as `(keyword argument...)`.
    fn apply(
        &mut self,
        scope: &mut ncl_object::Scope<'a>,
        struct_name: &str,
        fields: &ncl_object::HandleVec<'a, Word>,
    ) -> Result<(), ObjectError> {
        let key = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
        let key_name = symbol_name_string(scope.context(), scope.get(key).as_word())?;
        let argument = fields.as_slice().get(1).copied();
        match (key_name.trim_start_matches(':'), argument) {
            ("CONC-NAME", None) => self.conc_name = String::new(),
            ("CONC-NAME", Some(value)) => {
                let prefix = defstruct_conc_name(scope, scope.get(value).as_word())?;
                self.conc_name = prefix.unwrap_or_default();
            }
            ("CONSTRUCTOR", None) => {
                self.constructors
                    .push((Some(format!("MAKE-{struct_name}")), None));
                self.constructor_specified = true;
            }
            ("CONSTRUCTOR", Some(value)) => {
                let name = defstruct_name_or_nil(scope, scope.get(value).as_word())?;
                let lambda = fields.as_slice().get(2).copied();
                self.constructors.push((name, lambda));
                self.constructor_specified = true;
            }
            ("PREDICATE" | "COPIER" | "PRINT-FUNCTION", None) => {}
            ("PREDICATE", Some(value)) => self.predicate = Self::name(scope, value)?,
            ("COPIER", Some(value)) => self.copier = Self::name(scope, value)?,
            ("PRINT-FUNCTION", Some(value)) => self.print_function = Some(value),
            ("INCLUDE", Some(value)) => self.include(scope, value, fields)?,
            ("TYPE", Some(value)) => self.representation = Self::representation(scope, value)?,
            ("NAMED", None) => self.named = true,
            ("INITIAL-OFFSET", Some(value)) => {
                let offset = Fixnum::try_from_word(scope.get(value).as_word())
                    .map_err(|_| ObjectError::TypeError)?;
                self.initial_offset =
                    usize::try_from(offset.value()).map_err(|_| ObjectError::TypeError)?;
            }
            _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown options
        }
        Ok(())
    }

    fn name(
        scope: &ncl_object::Scope<'a>,
        value: ncl_object::Handle<'a, Word>,
    ) -> Result<DefstructName, ObjectError> {
        Ok(defstruct_name_or_nil(scope, scope.get(value).as_word())?
            .map_or(DefstructName::Disabled, DefstructName::Named))
    }

    /// `LIST`, `VECTOR`, or `(VECTOR element-type)`; `STRUCTURE` is the
    /// default representation.
    fn representation(
        scope: &mut ncl_object::Scope<'a>,
        value: ncl_object::Handle<'a, Word>,
    ) -> Result<Option<DefstructRepresentation<'a>>, ObjectError> {
        let word = scope.get(value).as_word();
        if !word.is_cons() {
            return match symbol_name_string(scope.context(), word)?.as_str() {
                "STRUCTURE" => Ok(None),
                "LIST" => Ok(Some(DefstructRepresentation::List)),
                "VECTOR" => Ok(Some(DefstructRepresentation::Vector(None))),
                _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown types
            };
        }
        let specifier = macro_list_to_handles(scope, value)?;
        let [head, element] = specifier.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        let (head, element) = (*head, *element);
        if symbol_name_string(scope.context(), scope.get(head).as_word())? != "VECTOR" {
            return Err(ObjectError::TypeError);
        }
        let element_word = scope.get(element).as_word();
        let general = element_word == Word::TRUE
            || (matches!(
                classify_object(scope.context(), element_word),
                ObjectRef::Symbol(_)
            ) && matches!(
                symbol_name_string(scope.context(), element_word)?.as_str(),
                "T" | "*"
            ));
        Ok(Some(DefstructRepresentation::Vector(
            (!general).then_some(element),
        )))
    }

    /// `(:include name slot...)`, or `(:include (name slot...))`.
    fn include(
        &mut self,
        scope: &mut ncl_object::Scope<'a>,
        value: ncl_object::Handle<'a, Word>,
        fields: &ncl_object::HandleVec<'a, Word>,
    ) -> Result<(), ObjectError> {
        let word = scope.get(value).as_word();
        if word == Word::NIL {
            self.include = None;
            return Ok(());
        }
        let (name, overrides) = if word.is_cons() {
            let include_fields = macro_list_to_handles(scope, value)?;
            let name = *include_fields
                .as_slice()
                .first()
                .ok_or(ObjectError::TypeError)?;
            (name, include_fields.as_slice().get(1..).unwrap_or_default().to_vec())
        } else {
            (value, fields.as_slice().get(2..).unwrap_or_default().to_vec())
        };
        let name_word = scope.get(name).as_word();
        self.include = Some(scope.root(ncl_object::Local::from_word(name_word)));
        for override_form in overrides {
            let slot_fields = if scope.get(override_form).as_word().is_cons() {
                macro_list_to_handles(scope, override_form)?
            } else {
                let slot_word = scope.get(override_form).as_word();
                scope.root_many(&[ncl_object::Local::from_word(slot_word)])
            };
            self.include_overrides
                .push(defstruct_slot_spec(scope, &slot_fields)?);
        }
        Ok(())
    }
}
