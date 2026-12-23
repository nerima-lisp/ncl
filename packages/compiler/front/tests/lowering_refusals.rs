//! Lambda lists the lowering refuses instead of miscompiling.

use ncl_compiler_front::{
    AuxParam, Expr, KeyParam, LambdaExpr, LambdaList, LowerError, OptionalParam, ParamName,
    SymbolRef, lower_toplevel,
};

fn symbol(name: &str) -> SymbolRef {
    SymbolRef::interned("COMMON-LISP-USER", name)
}

fn pattern() -> ParamName {
    ParamName::Pattern(Box::new(empty()))
}

const fn empty() -> LambdaList {
    LambdaList {
        required: Vec::new(),
        optional: Vec::new(),
        rest: None,
        keys: Vec::new(),
        key_section: false,
        allow_other_keys: false,
        aux: Vec::new(),
        whole: None,
        environment: None,
        body: None,
    }
}

const fn optional(
    name: ParamName,
    supplied_p: Option<ParamName>,
    default: Option<Expr>,
) -> OptionalParam {
    OptionalParam {
        name,
        default,
        supplied_p,
    }
}

fn key(name: ParamName, supplied_p: Option<ParamName>) -> KeyParam {
    KeyParam {
        keyword: SymbolRef::interned("KEYWORD", "K"),
        name,
        default: None,
        supplied_p,
    }
}

fn lower(lambda_list: LambdaList) -> Result<(), LowerError> {
    lower_toplevel(&Expr::Lambda(Box::new(LambdaExpr {
        lambda_list,
        declarations: Vec::new(),
        docstring: None,
        body: Vec::new(),
    })))
    .map(|_| ())
}

#[test]
fn a_destructuring_pattern_is_refused_at_every_parameter_position() {
    let named = || ParamName::Symbol(symbol("A"));
    let computed = || Some(Expr::Progn(Vec::new()));
    let lists = [
        LambdaList {
            required: vec![pattern()],
            ..empty()
        },
        LambdaList {
            optional: vec![optional(pattern(), None, None)],
            ..empty()
        },
        LambdaList {
            optional: vec![optional(named(), Some(pattern()), None)],
            ..empty()
        },
        LambdaList {
            required: vec![pattern()],
            optional: vec![optional(named(), None, computed())],
            ..empty()
        },
        LambdaList {
            rest: Some(pattern()),
            ..empty()
        },
        LambdaList {
            keys: vec![key(pattern(), None)],
            ..empty()
        },
        LambdaList {
            keys: vec![key(named(), Some(pattern()))],
            ..empty()
        },
        LambdaList {
            aux: vec![AuxParam {
                name: pattern(),
                default: None,
            }],
            ..empty()
        },
    ];
    for list in lists {
        let shown = format!("{list:?}");
        assert!(
            matches!(lower(list), Err(LowerError::UnsupportedLambdaList { .. })),
            "{shown}"
        );
    }
}

#[test]
fn more_parameters_than_an_argument_index_holds_are_refused() {
    let required = (0..300)
        .map(|index| ParamName::Symbol(symbol(&format!("P{index}"))))
        .collect();
    assert!(matches!(
        lower(LambdaList {
            required,
            ..empty()
        }),
        Err(LowerError::Ir { .. })
    ));
}
