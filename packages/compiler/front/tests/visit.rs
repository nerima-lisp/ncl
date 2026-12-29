//! Expression traversal and literal identity collection.

use std::collections::HashSet;

use ncl_compiler_front::ast::{
    Expr, FunctionDesignator, LambdaExpr, LetBinding, LocalFunction, Operator, TagbodyItem,
};
use ncl_compiler_front::visit::{literal_ids, walk};
use ncl_compiler_front::{
    AuxParam, EvalSituation, KeyParam, LambdaList, Literal, OptionalParam, ParamName, SymbolRef,
    TypeSpecifier,
};
use ncl_object::{ArrayElementType, ObjectError, ThreadContext};

const fn value() -> Expr {
    Expr::Constant(Literal::fixnum(7))
}

fn pattern() -> ParamName {
    let mut list = LambdaList::new();
    list.optional.push(OptionalParam {
        name: ParamName::Symbol(SymbolRef::interned("CL-USER", "NESTED")),
        default: Some(value()),
        supplied_p: None,
    });
    ParamName::Pattern(Box::new(list))
}

fn lambda() -> LambdaExpr {
    let mut list = LambdaList::new();
    list.required.push(pattern());
    list.optional.push(OptionalParam {
        name: pattern(),
        default: Some(value()),
        supplied_p: Some(pattern()),
    });
    list.rest = Some(pattern());
    list.keys.push(KeyParam {
        keyword: SymbolRef::keyword("K"),
        name: pattern(),
        default: Some(value()),
        supplied_p: Some(pattern()),
    });
    list.aux.push(AuxParam {
        name: pattern(),
        default: Some(value()),
    });
    list.body = Some(pattern());
    LambdaExpr {
        lambda_list: list,
        declarations: vec![],
        docstring: None,
        body: vec![value()],
    }
}

fn lambda_without_defaults() -> LambdaExpr {
    let name = ParamName::Symbol(SymbolRef::interned("CL-USER", "X"));
    let mut list = LambdaList::new();
    list.optional.push(OptionalParam {
        name: name.clone(),
        default: None,
        supplied_p: None,
    });
    list.keys.push(KeyParam {
        keyword: SymbolRef::keyword("X"),
        name: name.clone(),
        default: None,
        supplied_p: None,
    });
    list.aux.push(AuxParam {
        name,
        default: None,
    });
    LambdaExpr {
        lambda_list: list,
        declarations: vec![],
        docstring: None,
        body: vec![value()],
    }
}

fn additional_nodes() -> Vec<(Expr, usize)> {
    let name = SymbolRef::interned("CL-USER", "X");
    vec![
        (
            Expr::Call {
                operator: Operator::Name(name.clone()),
                arguments: vec![value()],
            },
            4,
        ),
        (
            Expr::Call {
                operator: Operator::GlobalName(name.clone()),
                arguments: vec![value()],
            },
            4,
        ),
        (Expr::Function(FunctionDesignator::Name(name.clone())), 2),
        (Expr::Progn(vec![value()]), 4),
        (
            Expr::Block {
                name: name.clone(),
                body: vec![value()],
            },
            4,
        ),
        (
            Expr::Locally {
                declarations: vec![],
                body: vec![value()],
            },
            4,
        ),
        (
            Expr::Macrolet {
                definitions: vec![],
                declarations: vec![],
                body: vec![value()],
            },
            4,
        ),
        (
            Expr::SymbolMacrolet {
                definitions: vec![],
                declarations: vec![],
                body: vec![value()],
            },
            4,
        ),
        (
            Expr::EvalWhen {
                situations: vec![EvalSituation::CompileToplevel],
                body: vec![value()],
            },
            2,
        ),
        (
            Expr::Let {
                sequential: false,
                bindings: vec![LetBinding {
                    name: name.clone(),
                    value: None,
                }],
                declarations: vec![],
                body: vec![value()],
            },
            4,
        ),
        (
            Expr::Labels {
                definitions: vec![LocalFunction {
                    name,
                    lambda: lambda(),
                }],
                declarations: vec![],
                body: vec![value()],
            },
            28,
        ),
    ]
}

fn assert_visitor_errors(original: &Expr, expected: usize) {
    let mut visited = 0;
    walk(&mut original.clone(), &mut |_, _| {
        visited += 1;
        Ok::<(), usize>(())
    })
    .unwrap_or_else(|error| panic!("unexpected visitor error {error}"));
    assert_eq!(visited, expected, "{original:?}");
    for fail_at in 0..visited {
        let mut calls = 0;
        let result = walk(&mut original.clone(), &mut |_, _| {
            let current = calls;
            calls += 1;
            if current == fail_at {
                Err(current)
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err(fail_at), "{original:?}");
        assert_eq!(calls, fail_at + 1, "{original:?}");
    }
}

#[test]
fn visitor_errors_stop_at_every_child_position() {
    let nodes = vec![
        Expr::Call {
            operator: Operator::Lambda(Box::new(lambda())),
            arguments: vec![value()],
        },
        Expr::Function(FunctionDesignator::Lambda(Box::new(lambda()))),
        Expr::Lambda(Box::new(lambda())),
        Expr::If {
            test: Box::new(value()),
            then: Box::new(value()),
            otherwise: Some(Box::new(value())),
        },
        Expr::EvalWhen {
            situations: vec![EvalSituation::Execute],
            body: vec![value()],
        },
        Expr::ReturnFrom {
            name: SymbolRef::interned("CL-USER", "B"),
            value: Some(Box::new(value())),
        },
        Expr::Tagbody(vec![TagbodyItem::Form(value())]),
        Expr::Catch {
            tag: Box::new(value()),
            body: vec![value()],
        },
        Expr::Throw {
            tag: Box::new(value()),
            value: Box::new(value()),
        },
        Expr::UnwindProtect {
            protected: Box::new(value()),
            cleanup: vec![value()],
        },
        Expr::Let {
            sequential: false,
            bindings: vec![LetBinding {
                name: SymbolRef::interned("CL-USER", "X"),
                value: Some(value()),
            }],
            declarations: vec![],
            body: vec![value()],
        },
        Expr::Progv {
            symbols: Box::new(value()),
            values: Box::new(value()),
            body: vec![value()],
        },
        Expr::Setq(vec![(SymbolRef::interned("CL-USER", "X"), value())]),
        Expr::MultipleValueCall {
            function: Box::new(value()),
            arguments: vec![value()],
        },
        Expr::MultipleValueProg1 {
            first: Box::new(value()),
            forms: vec![value()],
        },
        Expr::The {
            type_specifier: TypeSpecifier::new(Literal::T),
            value: Box::new(value()),
        },
        Expr::LoadTimeValue {
            form: Box::new(value()),
            read_only: false,
        },
        Expr::Flet {
            definitions: vec![LocalFunction {
                name: SymbolRef::interned("CL-USER", "F"),
                lambda: lambda(),
            }],
            declarations: vec![],
            body: vec![value()],
        },
        Expr::Lambda(Box::new(lambda_without_defaults())),
    ];
    let expected_counts = [28, 26, 26, 8, 4, 4, 4, 6, 6, 6, 6, 8, 4, 6, 6, 4, 4, 28, 4];
    assert_eq!(nodes.len(), expected_counts.len());
    for (original, expected) in nodes
        .into_iter()
        .zip(expected_counts)
        .chain(additional_nodes())
    {
        assert_visitor_errors(&original, expected);
    }
}

#[test]
fn eval_when_visits_body_only_for_execution_situations() {
    for (situations, expected) in [
        (vec![EvalSituation::Execute], 4),
        (vec![EvalSituation::Eval], 4),
        (vec![EvalSituation::CompileToplevel], 2),
        (vec![EvalSituation::LoadToplevel], 2),
        (vec![], 2),
    ] {
        let mut expr = Expr::EvalWhen {
            situations,
            body: vec![value()],
        };
        let mut visited = 0;
        walk(&mut expr, &mut |_, _| {
            visited += 1;
            Ok::<(), ()>(())
        })
        .unwrap_or_else(|()| panic!("visitor failed"));
        assert_eq!(visited, expected, "{expr:?}");
    }
}

#[test]
fn literal_identities_include_nested_arrays_vectors_and_lists() {
    let context = ThreadContext::new();
    let literal = Literal::Array {
        identity: 1,
        dimensions: vec![2],
        element_type: ArrayElementType::T,
        elements: vec![
            Literal::SpecializedArray {
                identity: 2,
                element_type: ArrayElementType::T,
                elements: vec![Literal::SharedString {
                    identity: 3,
                    characters: vec!['x'],
                }],
            },
            Literal::Vector(vec![
                Literal::list(
                    vec![Literal::SharedPathname {
                        identity: 4,
                        namestring: vec!['x'],
                    }],
                    Literal::Object { identity: 5 },
                ),
                Literal::Pathname(vec!['x']),
            ]),
        ],
    };
    let mut ids = HashSet::new();
    literal_ids::<ObjectError, _>(&literal, &mut ids, &context)
        .unwrap_or_else(|error| panic!("collect identities: {error}"));
    assert_eq!(ids, HashSet::from([1, 2, 3, 4, 5]));
}

#[test]
fn literal_identity_collection_propagates_stack_exhaustion() {
    let mut context = ThreadContext::new();
    let marker = 0_u8;
    context.set_stack_floor(
        std::ptr::from_ref(&marker)
            .addr()
            .saturating_sub(528 * 1024),
    );
    assert!(context.check_control_stack().is_ok());
    let constructors: [fn(Literal) -> Literal; 3] = [
        |element| Literal::Array {
            identity: 1,
            dimensions: vec![1],
            element_type: ArrayElementType::T,
            elements: vec![element],
        },
        |element| Literal::Vector(vec![element]),
        |element| Literal::list(vec![element], Literal::Nil),
    ];
    for construct in constructors {
        let mut literal = Literal::Nil;
        for _ in 0..1024 {
            literal = construct(literal);
        }
        let mut ids = HashSet::new();
        assert!(literal_ids::<ObjectError, _>(&literal, &mut ids, &context).is_err());
    }
}
