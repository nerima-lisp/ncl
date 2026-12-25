/// Positions of the required parameters in argument precedence order, as a list
/// of fixnums; `NIL` stands for the order of the lambda list.
const ARGUMENT_PRECEDENCE_KEY_NAME: &str = "%CLOS-ARGUMENT-PRECEDENCE-ORDER";

/// CLHS DEFGENERIC: the position of each parameter that `order` names, or `None`
/// unless `order` names every required parameter of `lambda_list` exactly once.
fn precedence_positions(
    ctx: &ThreadContext,
    lambda_list: Word,
    order: &[Word],
) -> Result<Option<Vec<usize>>, ObjectError> {
    let mut required = form_elements(ctx, lambda_list)?;
    required.truncate(required_parameter_count(ctx, lambda_list)?);
    if order.len() != required.len() || required.iter().any(|name| !order.contains(name)) {
        return Ok(None);
    }
    Ok(order
        .iter()
        .map(|name| required.iter().position(|parameter| parameter == name))
        .collect())
}

fn positions_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    positions: &[usize],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let positions = positions
        .iter()
        .map(|position| i64::try_from(*position).map(Word::fixnum))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ObjectError::Layout)?;
    let positions = scope.root_many(
        &positions
            .into_iter()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    scope.make_list(runtime, &positions)
}

/// The precedence list that the options of a DEFGENERIC form give, whose
/// lambda list and options are already checked.
fn defgeneric_argument_precedence<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: ncl_object::Handle<'ctx>,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let precedence = scope.intern(runtime, "KEYWORD", "ARGUMENT-PRECEDENCE-ORDER")?;
    for option in options.iter().copied() {
        let fields = form_elements(scope.context(), scope.get(option).as_word())?;
        let Some((name, order)) = fields.split_first() else {
            continue;
        };
        if *name == scope.get(precedence).as_word() {
            let lambda_list = scope.get(lambda_list).as_word();
            let positions = precedence_positions(scope.context(), lambda_list, order)?
                .ok_or(ObjectError::TypeError)?;
            return positions_list(scope, runtime, &positions);
        }
    }
    Ok(scope.root(Local::from_word(Word::NIL)))
}

fn set_argument_precedence<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    positions: &[usize],
) -> Result<(), ObjectError> {
    let positions = positions_list(scope, runtime, positions)?;
    let key = scope.intern(runtime, "NCL", ARGUMENT_PRECEDENCE_KEY_NAME)?;
    set_symbol_plist_property(scope, runtime, name, key, positions)
}

/// The recorded precedence of the generic function `name`; empty stands for the
/// order of the lambda list.
fn argument_precedence<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Vec<usize>, ObjectError> {
    let key = scope.intern(runtime, "NCL", ARGUMENT_PRECEDENCE_KEY_NAME)?;
    let Some(positions) = symbol_plist_property(scope, name, key)? else {
        return Ok(Vec::new());
    };
    form_elements(scope.context(), scope.get(positions).as_word())?
        .into_iter()
        .map(fixnum_argument)
        .collect()
}

/// `specificity`, one rank for each required parameter, in precedence order.
fn specificity_in_order(
    specificity: Vec<usize>,
    precedence: &[usize],
) -> Result<Vec<usize>, ObjectError> {
    if precedence.is_empty() {
        return Ok(specificity);
    }
    precedence
        .iter()
        .map(|position| {
            specificity
                .get(*position)
                .copied()
                .ok_or(ObjectError::Layout)
        })
        .collect()
}

/// Records the `:ARGUMENT-PRECEDENCE-ORDER` given to ENSURE-GENERIC-FUNCTION,
/// which names the parameters of the lambda list that `name` has by then.
fn apply_argument_precedence<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    order: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let order = form_elements(scope.context(), scope.get(order).as_word())?;
    let order = scope.root_many(
        &order
            .into_iter()
            .map(Local::<Word>::from_word)
            .collect::<Vec<_>>(),
    );
    let Some(lambda_list) = generic_lambda_list(scope, runtime, name)? else {
        return Err(defgeneric_program_error(scope));
    };
    let order = order
        .iter()
        .map(|parameter| scope.get(*parameter).as_word())
        .collect::<Vec<_>>();
    let lambda_list = scope.get(lambda_list).as_word();
    match precedence_positions(scope.context(), lambda_list, &order)? {
        Some(positions) => set_argument_precedence(scope, runtime, name, &positions),
        None => Err(defgeneric_program_error(scope)),
    }
}
