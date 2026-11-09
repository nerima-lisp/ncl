use super::*;

type SourceErrorCase = (String, Expr, HirBuildError);

fn unsupported_child_context(unit: u32) -> TestResult<(FormId, HirBuilder, Expr)> {
    let (base, builder, mut fixture) = context(unit);
    let child = unsupported_macrolet(&mut fixture)?;
    Ok((base, builder, child))
}

fn assert_parent_errors(
    base: FormId,
    builder: &mut HirBuilder,
    cases: &[SourceErrorCase],
) -> TestResult<()> {
    // CLHS 3.1.2.1.2 defines these parent forms. Each child is a parsed local
    // macro form that the HIR schema reports with a typed unsupported result.
    // CLHS HyperSpec Body/03_b
    for (index, (source, expr, expected)) in cases.iter().enumerate() {
        build_error(
            builder,
            FormId::new(base.compilation_unit(), u32::try_from(index)?),
            expr,
            source,
            *expected,
        )?;
    }
    Ok(())
}

#[test]
fn conditional_and_sequence_parents_preserve_child_source_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(111)?;
    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(if <child> t nil)",
                Expr::If {
                    test: Box::new(child.clone()),
                    then: Box::new(truth()),
                    otherwise: Some(Box::new(nil())),
                },
            ),
            child_error(
                "(if t <child> nil)",
                Expr::If {
                    test: Box::new(truth()),
                    then: Box::new(child.clone()),
                    otherwise: Some(Box::new(nil())),
                },
            ),
            child_error(
                "(if t nil <child>)",
                Expr::If {
                    test: Box::new(truth()),
                    then: Box::new(nil()),
                    otherwise: Some(Box::new(child.clone())),
                },
            ),
            child_error("(progn <child>)", Expr::Progn(vec![child])),
        ],
    )
}

#[test]
fn call_and_function_designator_parents_preserve_child_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(112)?;
    let lambda_doc = HirBuildError::Unrepresentable(UnsupportedHirForm::Docstring);
    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(user-function <child>)",
                Expr::Call {
                    operator: Operator::Name(user_symbol("USER-FUNCTION")),
                    arguments: vec![child.clone()],
                },
            ),
            child_error(
                "(values <child>)",
                Expr::Call {
                    operator: Operator::Name(cl_symbol("VALUES")),
                    arguments: vec![child.clone()],
                },
            ),
            child_error(
                "(funcall <child>)",
                Expr::Call {
                    operator: Operator::Name(cl_symbol("FUNCALL")),
                    arguments: vec![child.clone()],
                },
            ),
            child_error(
                "(funcall t <child>)",
                Expr::Call {
                    operator: Operator::Name(cl_symbol("FUNCALL")),
                    arguments: vec![truth(), child.clone()],
                },
            ),
            child_error(
                "((lambda () nil) <child>)",
                Expr::Call {
                    operator: Operator::Lambda(Box::new(plain_lambda(vec![nil()]))),
                    arguments: vec![child],
                },
            ),
            typed_error(
                "((lambda () doc nil))",
                Expr::Call {
                    operator: Operator::Lambda(Box::new(LambdaExpr {
                        docstring: Some("doc".into()),
                        ..plain_lambda(vec![nil()])
                    })),
                    arguments: Vec::new(),
                },
                lambda_doc,
            ),
            typed_error(
                "#'(lambda () doc nil)",
                Expr::Function(FunctionDesignator::Lambda(Box::new(LambdaExpr {
                    docstring: Some("doc".into()),
                    ..plain_lambda(vec![nil()])
                }))),
                lambda_doc,
            ),
        ],
    )
}

#[test]
fn binding_and_lambda_parents_preserve_child_source_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(113)?;
    let name = user_symbol("X");
    let mut optional = LambdaList::new();
    optional.optional.push(OptionalParam {
        name: ParamName::Symbol(user_symbol("X")),
        default: Some(child.clone()),
        supplied_p: None,
    });
    let mut keys = LambdaList::new();
    keys.keys.push(KeyParam {
        keyword: SymbolRef::keyword("X"),
        name: ParamName::Symbol(user_symbol("X")),
        default: Some(child.clone()),
        supplied_p: None,
    });
    let mut aux = LambdaList::new();
    aux.aux.push(AuxParam {
        name: ParamName::Symbol(user_symbol("X")),
        default: Some(child.clone()),
    });

    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(let ((x <child>)) nil)",
                Expr::Let {
                    sequential: false,
                    bindings: vec![LetBinding {
                        name: name.clone(),
                        value: Some(child.clone()),
                    }],
                    declarations: Vec::new(),
                    body: vec![nil()],
                },
            ),
            child_error(
                "(let ((x nil)) <child>)",
                Expr::Let {
                    sequential: false,
                    bindings: vec![LetBinding {
                        name: name.clone(),
                        value: Some(nil()),
                    }],
                    declarations: Vec::new(),
                    body: vec![child.clone()],
                },
            ),
            child_error("(setq x <child>)", Expr::Setq(vec![(name, child.clone())])),
            child_error(
                "(lambda (&optional (x <child>)) nil)",
                Expr::Lambda(Box::new(lambda(optional, Vec::new(), vec![nil()]))),
            ),
            child_error(
                "(lambda (&key (x <child>)) nil)",
                Expr::Lambda(Box::new(lambda(keys, Vec::new(), vec![nil()]))),
            ),
            child_error(
                "(lambda (&aux (x <child>)) nil)",
                Expr::Lambda(Box::new(lambda(aux, Vec::new(), vec![nil()]))),
            ),
            child_error(
                "(lambda () <child>)",
                Expr::Lambda(Box::new(plain_lambda(vec![child]))),
            ),
        ],
    )
}

#[test]
fn control_and_dynamic_parents_preserve_child_source_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(114)?;
    let exit = user_symbol("EXIT");
    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(block exit <child>)",
                Expr::Block {
                    name: exit.clone(),
                    body: vec![child.clone()],
                },
            ),
            child_error(
                "(block exit (return-from exit <child>))",
                Expr::Block {
                    name: exit.clone(),
                    body: vec![Expr::ReturnFrom {
                        name: exit,
                        value: Some(Box::new(child.clone())),
                    }],
                },
            ),
            child_error(
                "(tagbody <child>)",
                Expr::Tagbody(vec![TagbodyItem::Form(child.clone())]),
            ),
            child_error(
                "(catch <child> nil)",
                Expr::Catch {
                    tag: Box::new(child.clone()),
                    body: Vec::new(),
                },
            ),
            child_error(
                "(catch t <child>)",
                Expr::Catch {
                    tag: Box::new(truth()),
                    body: vec![child.clone()],
                },
            ),
            child_error(
                "(throw <child> nil)",
                Expr::Throw {
                    tag: Box::new(child.clone()),
                    value: Box::new(nil()),
                },
            ),
            child_error(
                "(throw t <child>)",
                Expr::Throw {
                    tag: Box::new(truth()),
                    value: Box::new(child.clone()),
                },
            ),
            child_error(
                "(unwind-protect <child>)",
                Expr::UnwindProtect {
                    protected: Box::new(child.clone()),
                    cleanup: Vec::new(),
                },
            ),
            child_error(
                "(unwind-protect nil <child>)",
                Expr::UnwindProtect {
                    protected: Box::new(nil()),
                    cleanup: vec![child.clone()],
                },
            ),
            child_error(
                "(progv <child> nil nil)",
                Expr::Progv {
                    symbols: Box::new(child.clone()),
                    values: Box::new(nil()),
                    body: vec![nil()],
                },
            ),
            child_error(
                "(progv nil <child> nil)",
                Expr::Progv {
                    symbols: Box::new(nil()),
                    values: Box::new(child.clone()),
                    body: vec![nil()],
                },
            ),
            child_error(
                "(progv nil nil <child>)",
                Expr::Progv {
                    symbols: Box::new(nil()),
                    values: Box::new(nil()),
                    body: vec![child],
                },
            ),
        ],
    )
}

#[test]
fn multiple_value_and_evaluation_parents_preserve_child_source_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(115)?;
    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(multiple-value-call <child>)",
                Expr::MultipleValueCall {
                    function: Box::new(child.clone()),
                    arguments: Vec::new(),
                },
            ),
            child_error(
                "(multiple-value-call #'list <child>)",
                Expr::MultipleValueCall {
                    function: Box::new(Expr::Function(FunctionDesignator::Name(cl_symbol("LIST")))),
                    arguments: vec![child.clone()],
                },
            ),
            child_error(
                "(multiple-value-prog1 <child>)",
                Expr::MultipleValueProg1 {
                    first: Box::new(child.clone()),
                    forms: Vec::new(),
                },
            ),
            child_error(
                "(multiple-value-prog1 nil <child>)",
                Expr::MultipleValueProg1 {
                    first: Box::new(nil()),
                    forms: vec![child.clone()],
                },
            ),
            child_error(
                "(the integer <child>)",
                Expr::The {
                    type_specifier: TypeSpecifier::new(literal_symbol("INTEGER")),
                    value: Box::new(child.clone()),
                },
            ),
            child_error(
                "(eval-when (:execute) <child>)",
                Expr::EvalWhen {
                    situations: vec![EvalSituation::Execute],
                    body: vec![child.clone()],
                },
            ),
            child_error(
                "(load-time-value <child>)",
                Expr::LoadTimeValue {
                    form: Box::new(child.clone()),
                    read_only: false,
                },
            ),
            child_error(
                "(locally <child>)",
                Expr::Locally {
                    declarations: Vec::new(),
                    body: vec![child.clone()],
                },
            ),
            child_error(
                "(symbol-macrolet () <child>)",
                Expr::SymbolMacrolet {
                    definitions: Vec::new(),
                    declarations: Vec::new(),
                    body: vec![child],
                },
            ),
        ],
    )
}

#[test]
fn local_function_and_declaration_parents_preserve_child_errors() -> TestResult<()> {
    let (base, mut builder, child) = unsupported_child_context(116)?;
    let local = local_function(vec![nil()], Vec::new());
    assert_parent_errors(
        base,
        &mut builder,
        &[
            child_error(
                "(flet ((local () <child>)) nil)",
                local_forms(
                    false,
                    local_function(vec![child.clone()], Vec::new()),
                    Vec::new(),
                    vec![nil()],
                ),
            ),
            child_error(
                "(flet ((local () nil)) <child>)",
                local_forms(false, local, Vec::new(), vec![child.clone()]),
            ),
            child_error(
                "(labels ((local () <child>)) nil)",
                local_forms(
                    true,
                    local_function(vec![child.clone()], Vec::new()),
                    Vec::new(),
                    vec![nil()],
                ),
            ),
            child_error(
                "(labels ((local () nil)) <child>)",
                local_forms(
                    true,
                    local_function(vec![nil()], Vec::new()),
                    Vec::new(),
                    vec![child],
                ),
            ),
        ],
    )
}

#[test]
fn declaration_type_errors_keep_their_typed_payloads() -> TestResult<()> {
    let (base, mut builder, _child) = unsupported_child_context(117)?;
    let invalid_type = HirBuildError::Unrepresentable(UnsupportedHirForm::TypeSpecifier);
    assert_parent_errors(
        base,
        &mut builder,
        &[
            typed_error(
                "(let () (declare (type 9 x)) nil)",
                Expr::Let {
                    sequential: false,
                    bindings: Vec::new(),
                    declarations: vec![bad_type_declaration()],
                    body: vec![nil()],
                },
                invalid_type,
            ),
            typed_error(
                "(lambda () (declare (type 9 x)) nil)",
                Expr::Lambda(Box::new(lambda(
                    LambdaList::new(),
                    vec![bad_type_declaration()],
                    vec![nil()],
                ))),
                invalid_type,
            ),
            typed_error(
                "(flet ((local () (declare (type 9 x)) nil)) nil)",
                local_forms(
                    false,
                    local_function(vec![nil()], vec![bad_type_declaration()]),
                    Vec::new(),
                    vec![nil()],
                ),
                invalid_type,
            ),
            typed_error(
                "(flet ((local () nil)) (declare (type 9 x)) nil)",
                local_forms(
                    false,
                    local_function(vec![nil()], Vec::new()),
                    vec![bad_type_declaration()],
                    vec![nil()],
                ),
                invalid_type,
            ),
            typed_error(
                "(labels ((local () (declare (type 9 x)) nil)) nil)",
                local_forms(
                    true,
                    local_function(vec![nil()], vec![bad_type_declaration()]),
                    Vec::new(),
                    vec![nil()],
                ),
                invalid_type,
            ),
            typed_error(
                "(labels ((local () nil)) (declare (type 9 x)) nil)",
                local_forms(
                    true,
                    local_function(vec![nil()], Vec::new()),
                    vec![bad_type_declaration()],
                    vec![nil()],
                ),
                invalid_type,
            ),
        ],
    )
}
