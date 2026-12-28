// A `:CLOS-CORE` vector holds the methods that a continuation calls after the
// around methods: the tag, the combination, the lists of the before, primary and
// after methods, the combination kind by its place in `CORE_KINDS`, the
// continuation of the first primary method, the number of before methods, and
// then every function to call with `T` when it is a builtin.
// `lib_next_method_check.rs` reads the list of the primary methods.
const CORE_FIELDS: usize = 8;

const CORE_KINDS: [MethodCombination; 11] = [
    MethodCombination::Standard,
    MethodCombination::Plus,
    MethodCombination::And,
    MethodCombination::Append,
    MethodCombination::List,
    MethodCombination::Max,
    MethodCombination::Min,
    MethodCombination::Nconc,
    MethodCombination::Or,
    MethodCombination::Progn,
    MethodCombination::CustomShort,
];

/// The words of a simple vector, read under one heap lock. They are not roots.
fn simple_vector_words(ctx: &ThreadContext, vector: Word) -> Result<Vec<Word>, ObjectError> {
    let length = simple_vector_length(ctx, vector)?;
    ctx.read_object_words(vector, ncl_object::widetag::SIMPLE_VECTOR, 1..length + 1)
}

fn count_word(count: usize) -> Result<Word, ObjectError> {
    i64::try_from(count)
        .map(Word::fixnum)
        .map_err(|_| ObjectError::Layout)
}

fn word_count(word: Word) -> Result<usize, ObjectError> {
    word.as_fixnum()
        .and_then(|count| usize::try_from(count).ok())
        .ok_or(ObjectError::Layout)
}

const fn flag_word(flag: bool) -> Word {
    if flag { Word::TRUE } else { Word::NIL }
}

/// Whether `function` is a builtin, which takes neither a continuation nor the
/// argument list before its arguments.
fn is_builtin_method(
    ctx: &ThreadContext,
    runtime: &Runtime,
    function: Word,
) -> Result<bool, ObjectError> {
    let function = FunctionObject::try_from(function)?;
    Ok(runtime.builtin_descriptor(ctx, function).is_some())
}

/// What a continuation calls first. The words are not roots.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SelectedCall {
    Method {
        function: Word,
        next: Word,
        builtin: bool,
    },
    Core(Word),
}

fn selected_call(
    ctx: &ThreadContext,
    runtime: &Runtime,
    continuation: Word,
) -> Result<SelectedCall, ObjectError> {
    let is_core = |word| matches!(classify_object(ctx, word), ObjectRef::SimpleVector(_));
    if continuation == Word::NIL {
        return Err(ObjectError::UndefinedFunction);
    }
    if !continuation.is_cons() && is_core(continuation) {
        return Ok(SelectedCall::Core(continuation));
    }
    let function = car(ctx, continuation)?;
    if is_core(function) {
        return Ok(SelectedCall::Core(function));
    }
    Ok(SelectedCall::Method {
        function,
        next: next_continuation(ctx, continuation)?,
        builtin: is_builtin_method(ctx, runtime, function)?,
    })
}

/// Calls the method `function`. The words need no root before the call: the
/// caller roots them, and nothing allocates until then.
#[expect(
    clippy::too_many_arguments,
    reason = "The call keeps the function, its calling convention, and the active call state explicit."
)]
fn call_method_words<C: ncl_object::FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    builtin: bool,
    next: Word,
    argument_list: Word,
    arguments: &[Word],
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(function)?;
    let mut words = Vec::with_capacity(arguments.len() + 2);
    if !builtin {
        words.extend([next, argument_list]);
    }
    words.extend_from_slice(arguments);
    caller.call_function(
        ctx,
        runtime,
        ncl_object::FunctionDesignator::Function(function),
        ncl_object::FunctionArguments::new(&words),
        values,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "The call keeps rooted arguments, continuation, caller, and result values explicit."
)]
fn call_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    next: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [function, argument_list, next] =
        [function, argument_list, next].map(|handle| scope.get(handle).as_word());
    let builtin = is_builtin_method(scope.context(), runtime, function)?;
    let arguments = handle_words(scope, arguments);
    let result = call_method_words(
        scope.context_mut(),
        runtime,
        function,
        builtin,
        next,
        argument_list,
        &arguments,
        caller,
        values,
    )?;
    Ok(scope.root(Local::from_word(result)))
}

/// Calls the first method of `continuation` with the elements of
/// `argument_list`, which are `arguments`.
fn invoke_continuation<C: ncl_object::FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    continuation: Word,
    arguments: &[Word],
    argument_list: Word,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let call = selected_call(ctx, runtime, continuation)?;
    invoke_selected_call(ctx, runtime, call, arguments, argument_list, caller, values)
}

fn invoke_selected_call<C: ncl_object::FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    call: SelectedCall,
    arguments: &[Word],
    argument_list: Word,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    match call {
        SelectedCall::Method {
            function,
            next,
            builtin,
        } => call_method_words(
            ctx,
            runtime,
            function,
            builtin,
            next,
            argument_list,
            arguments,
            caller,
            values,
        ),
        SelectedCall::Core(core) => lib_dispatch_effective_methods::invoke_core(
            ctx,
            runtime,
            core,
            arguments,
            argument_list,
            caller,
            values,
        ),
    }
}

/// The continuation that calls the methods of the groups: the primary methods of
/// the standard combination alone, a `:CLOS-CORE` vector, or the around methods
/// and then that vector.
fn dispatch_continuation<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    before: &ncl_object::HandleVec<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    after: &ncl_object::HandleVec<'ctx>,
    around: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let kind = dispatch_combination_kind(scope, runtime, combination)?;
    let standard = kind == MethodCombination::Standard;
    if standard && before.is_empty() && after.is_empty() && around.is_empty() {
        return scope.make_list(runtime, primary);
    }
    let rest = remaining_methods(scope, primary);
    let next = scope.make_list(runtime, &rest)?;
    // Only the standard combination leaves a next method, which needs the name.
    let called = methods_only(scope, primary);
    let called = called
        .as_slice()
        .get(..if standard { 1 } else { called.len() })
        .ok_or(ObjectError::UndefinedFunction)?;
    let kind = CORE_KINDS
        .iter()
        .position(|known| *known == kind)
        .ok_or(ObjectError::Layout)?;
    let tag = existing_or_intern(scope, runtime, "KEYWORD", "CLOS-CORE")?;
    let before_list = scope.make_list(runtime, before)?;
    let primary_list = scope.make_list(runtime, primary)?;
    let after_list = scope.make_list(runtime, after)?;
    let numbers = [count_word(kind)?, count_word(before.len())?];
    let [kind, before_count] = numbers.map(|number| scope.root(Local::from_word(number)));
    let mut fields = scope.root_many(&[]);
    let head: [ncl_object::Handle<'ctx>; CORE_FIELDS] = [
        tag,
        combination,
        before_list,
        primary_list,
        after_list,
        kind,
        next,
        before_count,
    ];
    for field in head {
        dispatch_push_handle(scope, &mut fields, field);
    }
    for function in before.iter().chain(called).chain(after.iter()).copied() {
        let word = scope.get(function).as_word();
        let builtin = flag_word(is_builtin_method(scope.context(), runtime, word)?);
        dispatch_push_handle(scope, &mut fields, function);
        fields.push(scope, Local::from_word(builtin));
    }
    let core = scope.make_simple_vector(runtime, &fields)?;
    if around.is_empty() {
        return Ok(core);
    }
    let mut methods = scope.root_many(&[]);
    for function in around.iter().copied().chain(std::iter::once(core)) {
        dispatch_push_handle(scope, &mut methods, function);
    }
    scope.make_list(runtime, &methods)
}
