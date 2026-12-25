use super::{
    CORE_FIELDS, CORE_KINDS, Local, MethodCombination, MultipleValues, ObjectError, Runtime, Scope,
    ThreadContext, Word, call_method_words, dispatch_list_to_handles, handle_words, root_words,
    short_combination_descriptor, simple_vector_words, symbol_function, word_count,
};

/// A method of a `:CLOS-CORE` vector.
#[derive(Clone, Copy)]
struct CoreMethod<'ctx> {
    function: ncl_object::Handle<'ctx>,
    builtin: bool,
}

/// The rooted arguments of a call that several methods receive.
struct CoreCall<'call, 'ctx, C> {
    runtime: &'call Runtime,
    combination: ncl_object::Handle<'ctx>,
    arguments: ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &'call mut C,
    values: &'call mut MultipleValues,
}

impl<'ctx, C: ncl_object::FunctionCaller> CoreCall<'_, 'ctx, C> {
    fn method(
        &mut self,
        scope: &mut Scope<'ctx>,
        method: CoreMethod<'ctx>,
        next: Word,
    ) -> Result<Word, ObjectError> {
        let [function, argument_list] =
            [method.function, self.argument_list].map(|handle| scope.get(handle).as_word());
        let arguments = handle_words(scope, &self.arguments);
        call_method_words(
            scope.context_mut(),
            self.runtime,
            function,
            method.builtin,
            next,
            argument_list,
            &arguments,
            self.caller,
            self.values,
        )
    }

    /// The first method is the primary one, and the others are the after methods.
    fn standard(
        &mut self,
        scope: &mut Scope<'ctx>,
        before: &[CoreMethod<'ctx>],
        others: &[CoreMethod<'ctx>],
        next: ncl_object::Handle<'ctx>,
    ) -> Result<Word, ObjectError> {
        for method in before.iter().copied() {
            self.method(scope, method, Word::NIL)?;
        }
        let (primary, after) = others.split_first().ok_or(ObjectError::UndefinedFunction)?;
        let next = scope.get(next).as_word();
        let result = self.method(scope, *primary, next)?;
        if after.is_empty() {
            return Ok(result);
        }
        let returned = if self.values.is_explicit() {
            root_words(scope, self.values.as_slice())
        } else {
            root_words(scope, &[result])
        };
        let result = scope.root::<Word>(Local::from_word(result));
        for method in after.iter().copied() {
            self.method(scope, method, Word::NIL)?;
        }
        self.values.set(&handle_words(scope, &returned));
        Ok(scope.get(result).as_word())
    }

    /// The result of the first method for which `stops` holds, or of the last one.
    fn until(
        &mut self,
        scope: &mut Scope<'ctx>,
        methods: &[CoreMethod<'ctx>],
        stops: impl Fn(Word) -> bool,
    ) -> Result<Word, ObjectError> {
        let mut last = None;
        for method in methods.iter().copied() {
            let result = self.method(scope, method, Word::NIL)?;
            if stops(result) {
                return Ok(result);
            }
            last = Some(result);
        }
        last.ok_or(ObjectError::UndefinedFunction)
    }

    fn results(
        &mut self,
        scope: &mut Scope<'ctx>,
        methods: &[CoreMethod<'ctx>],
    ) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
        let mut results = scope.root_many(&[]);
        for method in methods.iter().copied() {
            let result = self.method(scope, method, Word::NIL)?;
            results.push(scope, Local::from_word(result));
        }
        Ok(results)
    }

    fn operator(
        &mut self,
        scope: &mut Scope<'ctx>,
        operator: ncl_object::Handle<'ctx>,
        results: &ncl_object::HandleVec<'ctx>,
    ) -> Result<Word, ObjectError> {
        let function = symbol_function(scope.context(), scope.get(operator).as_word())?;
        let function = scope.root(Local::from_word(function));
        let result =
            scope.call_function(self.runtime, function, results, self.caller, self.values)?;
        Ok(scope.get(result).as_word())
    }

    /// A combination that `DEFINE-METHOD-COMBINATION` defined in its short form.
    fn custom_short(
        &mut self,
        scope: &mut Scope<'ctx>,
        methods: &[CoreMethod<'ctx>],
    ) -> Result<Word, ObjectError> {
        let descriptor = short_combination_descriptor(scope, self.runtime, self.combination)?
            .ok_or(ObjectError::TypeError)?;
        let descriptor = dispatch_list_to_handles(scope, descriptor)?;
        let [operator, identity] = descriptor.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        let identity = scope.get(*identity).as_word() != Word::NIL;
        let results = self.results(scope, methods)?;
        if let [only] = results.as_slice()
            && identity
        {
            return Ok(scope.get(*only).as_word());
        }
        self.operator(scope, *operator, &results)
    }
}

/// Calls the methods of the `:CLOS-CORE` vector `core`. The words need no root:
/// nothing allocates before this function roots them.
pub fn invoke_core<C: ncl_object::FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    core: Word,
    arguments: &[Word],
    argument_list: Word,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let fields = simple_vector_words(ctx, core)?;
    let Some((
        &[
            _tag,
            combination,
            _before,
            _primary,
            _after,
            kind,
            next,
            before_count,
        ],
        calls,
    )) = fields.split_first_chunk::<CORE_FIELDS>()
    else {
        return Err(ObjectError::Layout);
    };
    let kind = *CORE_KINDS
        .get(word_count(kind)?)
        .ok_or(ObjectError::Layout)?;
    let mut scope = Scope::new(ctx);
    let scope = &mut scope;
    let methods = calls
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[function, builtin]| CoreMethod {
            function: scope.root(Local::from_word(*function)),
            builtin: *builtin != Word::NIL,
        })
        .collect::<Vec<_>>();
    let mut call = CoreCall {
        runtime,
        combination: scope.root(Local::from_word(combination)),
        arguments: root_words(scope, arguments),
        argument_list: scope.root(Local::from_word(argument_list)),
        caller,
        values,
    };
    match kind {
        MethodCombination::Standard => {
            let next = scope.root(Local::from_word(next));
            let (before, others) = methods
                .split_at_checked(word_count(before_count)?)
                .ok_or(ObjectError::Layout)?;
            call.standard(scope, before, others, next)
        }
        MethodCombination::And => call.until(scope, &methods, |result| result == Word::NIL),
        MethodCombination::Or => call.until(scope, &methods, |result| result != Word::NIL),
        MethodCombination::Progn => call.until(scope, &methods, |_| false),
        MethodCombination::CustomShort => call.custom_short(scope, &methods),
        MethodCombination::Plus
        | MethodCombination::Append
        | MethodCombination::List
        | MethodCombination::Max
        | MethodCombination::Min
        | MethodCombination::Nconc => {
            let results = call.results(scope, &methods)?;
            call.operator(scope, call.combination, &results)
        }
    }
}
