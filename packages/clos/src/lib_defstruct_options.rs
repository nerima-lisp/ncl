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

struct DefstructOptions<'a> {
    include: Option<ncl_object::Handle<'a, Word>>,
    include_overrides: Vec<(
        ncl_object::Handle<'a, Word>,
        ncl_object::Handle<'a, Word>,
        bool,
    )>,
    conc_name: Option<String>,
    constructors: Vec<(Option<String>, Option<ncl_object::Handle<'a, Word>>)>,
    constructor_specified: bool,
    predicate: DefstructName,
    copier: DefstructName,
    print_function: Option<ncl_object::Handle<'a, Word>>,
}

impl<'a> DefstructOptions<'a> {
    const fn new() -> Self {
        Self {
            include: None,
            include_overrides: Vec::new(),
            conc_name: None,
            constructors: Vec::new(),
            constructor_specified: false,
            predicate: DefstructName::Default,
            copier: DefstructName::Default,
            print_function: None,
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
            ("CONC-NAME", None) => self.conc_name = Some(String::new()),
            ("CONC-NAME", Some(value)) => {
                let prefix = defstruct_conc_name(scope, scope.get(value).as_word())?;
                self.conc_name = Some(prefix.unwrap_or_default());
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
            ("TYPE", Some(value))
                if symbol_name_string(scope.context(), scope.get(value).as_word())?
                    == "STRUCTURE" => {}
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
