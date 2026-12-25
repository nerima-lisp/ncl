//! Declaration specifiers parse, and declarations reach the environment.
#![expect(
    clippy::unwrap_used,
    reason = "These tests unwrap valid parser and IR fixtures so failures identify the input case."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::{
    Declaration, Expr, FrontError, LexicalEnv, Literal, Quality, SymbolRef, TypeSpecifier,
};
use ncl_object::{Word, make_simple_vector};

/// Build a `(declare specifier*)` form.
fn declare(f: &mut Fixture, specifiers: &[Word]) -> Word {
    let head = f.cl("DECLARE");
    let mut elements = vec![head];
    elements.extend_from_slice(specifiers);
    f.list(&elements)
}

/// Parse one declaration specifier out of a `(declare ...)` form.
fn parse_one(f: &mut Fixture, specifier: Word) -> Declaration {
    let form = declare(f, &[specifier]);
    let declarations = f.declarations(form).unwrap();
    assert_eq!(declarations.len(), 1);
    declarations.into_iter().next().unwrap()
}

#[test]
fn special_parses_its_variables() {
    let mut f = Fixture::new();
    let special = f.cl("SPECIAL");
    let x = f.user("X");
    let specifier = f.list(&[special, x]);
    match parse_one(&mut f, specifier) {
        Declaration::Special(names) => {
            assert_eq!(names.len(), 1);
            assert_eq!(names[0].name, "X");
        }
        other => panic!("expected Special, got {other:?}"),
    }
}

#[test]
fn type_parses_its_specifier_and_variables() {
    let mut f = Fixture::new();
    let type_name = f.cl("TYPE");
    let integer = f.cl("INTEGER");
    let x = f.user("X");
    let specifier = f.list(&[type_name, integer, x]);
    match parse_one(&mut f, specifier) {
        Declaration::Type {
            type_specifier,
            names,
        } => {
            assert_eq!(names.len(), 1);
            assert_eq!(
                type_specifier,
                TypeSpecifier::new(ncl_compiler_front::Literal::Symbol(
                    ncl_compiler_front::SymbolRef::interned("COMMON-LISP", "INTEGER")
                ))
            );
        }
        other => panic!("expected Type, got {other:?}"),
    }
}

#[test]
fn ftype_parses_its_specifier_and_name() {
    let mut f = Fixture::new();
    let ftype = f.cl("FTYPE");
    let integer = f.cl("INTEGER");
    let name = f.user("F");
    let specifier = f.list(&[ftype, integer, name]);
    assert!(matches!(
        parse_one(&mut f, specifier),
        Declaration::Ftype { .. }
    ));
}

#[test]
fn inline_notinline_dynamic_extent_ignore_and_ignorable_parse() {
    let mut f = Fixture::new();
    let name = f.user("X");
    for keyword in [
        "INLINE",
        "NOTINLINE",
        "DYNAMIC-EXTENT",
        "IGNORE",
        "IGNORABLE",
    ] {
        let head = f.cl(keyword);
        let specifier = f.list(&[head, name]);
        let declaration = parse_one(&mut f, specifier);
        assert!(
            matches!(
                declaration,
                Declaration::Inline(_)
                    | Declaration::Notinline(_)
                    | Declaration::DynamicExtent(_)
                    | Declaration::Ignore(_)
                    | Declaration::Ignorable(_)
            ),
            "{keyword} produced {declaration:?}"
        );
    }
}

#[test]
fn optimize_parses_qualities() {
    let mut f = Fixture::new();
    let optimize = f.cl("OPTIMIZE");
    let speed = f.cl("SPEED");
    let value = Word::fixnum(3);
    let quality = f.list(&[speed, value]);
    let specifier = f.list(&[optimize, quality]);
    match parse_one(&mut f, specifier) {
        Declaration::Optimize(qualities) => {
            assert_eq!(qualities.len(), 1);
            assert_eq!(qualities[0].quality, Quality::Speed);
            assert_eq!(qualities[0].value, 3);
        }
        other => panic!("expected Optimize, got {other:?}"),
    }
}

#[test]
fn optimize_bare_quality_defaults_to_three() {
    let mut f = Fixture::new();
    let optimize = f.cl("OPTIMIZE");
    let safety = f.cl("SAFETY");
    let specifier = f.list(&[optimize, safety]);
    match parse_one(&mut f, specifier) {
        Declaration::Optimize(qualities) => {
            assert_eq!(qualities.len(), 1);
            assert_eq!(qualities[0].quality, Quality::Safety);
            assert_eq!(qualities[0].value, 3);
        }
        other => panic!("expected Optimize, got {other:?}"),
    }
}

#[test]
fn an_unknown_specifier_is_retained() {
    let mut f = Fixture::new();
    let unknown = f.intern("NCL-EXT", "SOME-DECLARATION");
    let argument = f.user("X");
    let specifier = f.list(&[unknown, argument]);
    match parse_one(&mut f, specifier) {
        Declaration::Unknown { name, arguments } => {
            assert_eq!(name.name, "SOME-DECLARATION");
            assert_eq!(arguments.len(), 1);
        }
        other => panic!("expected Unknown, got {other:?}"),
    }
}

#[test]
fn a_let_body_keeps_its_declarations() {
    let mut f = Fixture::new();
    let x = f.user("X");
    let binding = f.list(&[x, Word::fixnum(1)]);
    let bindings = f.list(&[binding]);
    let special = f.cl("SPECIAL");
    let specifier = f.list(&[special, x]);
    let declaration = declare(&mut f, &[specifier]);
    let body = f.user("X");
    let form = f.form("LET", &[bindings, declaration, body]);
    match f.expand(form).unwrap() {
        Expr::Let {
            declarations, body, ..
        } => {
            assert_eq!(declarations.len(), 1);
            assert!(declarations[0].is_special());
            assert_eq!(body.len(), 1);
        }
        other => panic!("expected Let, got {other:?}"),
    }
}

#[test]
fn lambda_body_prefix_allows_declarations_around_docstrings() {
    let mut f = Fixture::new();
    let special = f.cl("SPECIAL");
    let variable = f.user("X");
    let specifier = f.list(&[special, variable]);
    let declaration = declare(&mut f, &[specifier]);
    let docstring = f.string("doc");
    let body_form = f.user("BODY");

    for forms in [
        &[docstring, declaration, body_form][..],
        &[declaration, docstring, body_form][..],
    ] {
        let body = f.expand_body(forms).unwrap();
        assert_eq!(body.declarations.len(), 1);
        assert_eq!(body.docstring.as_deref(), Some("doc"));
        assert_eq!(body.forms.len(), 1);
    }

    let terminal_string = f.string("value");
    let body = f.expand_body(&[terminal_string]).unwrap();
    assert!(body.declarations.is_empty());
    assert_eq!(body.docstring, None);
    assert_eq!(body.forms.len(), 1);
}

#[test]
fn the_environment_reports_special_and_typed_variables() {
    let mut env = LexicalEnv::new();
    let x = ncl_compiler_front::SymbolRef::interned("COMMON-LISP-USER", "X");
    env.push_scope();
    env.bind_special(x.clone());
    assert!(env.is_special(&x));
    assert!(env.lookup_variable(&x).unwrap().is_special());

    let y = ncl_compiler_front::SymbolRef::interned("COMMON-LISP-USER", "Y");
    let specifier = TypeSpecifier::new(ncl_compiler_front::Literal::Symbol(
        ncl_compiler_front::SymbolRef::interned("COMMON-LISP", "INTEGER"),
    ));
    env.declare_type(y.clone(), specifier.clone());
    assert_eq!(env.variable_type(&y), Some(&specifier));
    assert!(!env.is_special(&y));

    env.pop_scope();
    assert!(env.lookup_variable(&x).is_none());
}

#[test]
fn ignore_declarations_drop_function_references_and_keep_variables() {
    let mut f = Fixture::new();
    let function = f.cl("FUNCTION");
    let setf = f.cl("SETF");
    let name = f.user("F");
    let place = f.user("G");
    let variable = f.user("X");
    let plain = f.list(&[function, name]);
    let setf_name = f.list(&[setf, place]);
    let setf_reference = f.list(&[function, setf_name]);
    for keyword in ["DYNAMIC-EXTENT", "IGNORE", "IGNORABLE"] {
        let head = f.cl(keyword);
        let specifier = f.list(&[head, plain, setf_reference, variable]);
        match parse_one(&mut f, specifier) {
            Declaration::DynamicExtent(names)
            | Declaration::Ignore(names)
            | Declaration::Ignorable(names) => {
                assert_eq!(names.len(), 1, "{keyword}");
                assert_eq!(names[0].name, "X", "{keyword}");
            }
            other => panic!("{keyword} produced {other:?}"),
        }
    }
}

#[test]
fn ignore_declarations_reject_data_that_name_no_variable_or_function() {
    let mut f = Fixture::new();
    let function = f.cl("FUNCTION");
    let quote = f.cl("QUOTE");
    let setf = f.cl("SETF");
    let name = f.user("F");
    let one = Word::fixnum(1);
    let not_setf = f.list(&[quote, name]);
    let short_setf = f.list(&[setf]);
    let setf_number = f.list(&[setf, one]);
    let malformed = [
        one,
        f.list(&[function]),
        f.list(&[quote, name]),
        f.list(&[function, one]),
        f.list(&[function, not_setf]),
        f.list(&[function, short_setf]),
        f.list(&[function, setf_number]),
    ];
    for keyword in ["DYNAMIC-EXTENT", "IGNORE", "IGNORABLE"] {
        for datum in malformed {
            let head = f.cl(keyword);
            let specifier = f.list(&[head, datum]);
            let form = declare(&mut f, &[specifier]);
            assert!(
                matches!(
                    f.declarations(form),
                    Err(FrontError::MalformedDeclaration { .. })
                ),
                "{keyword} accepted a malformed argument"
            );
        }
    }
}

#[test]
fn an_ftype_without_a_function_type_gives_no_result_hint() {
    let mut f = Fixture::new();
    let fixnum = f.cl("FIXNUM");
    let values = f.cl("VALUES");
    let not_function = f.list(&[values, Word::NIL, fixnum]);
    for function_type in [fixnum, not_function] {
        let ftype_name = f.cl("FTYPE");
        let function_name = f.user("F");
        let ftype = f.list(&[ftype_name, function_type, function_name]);
        let declaration = declare(&mut f, &[ftype]);
        let call = f.list(&[function_name]);
        let locally = f.form("LOCALLY", &[declaration, call]);
        let expanded = f.expand(locally).unwrap();
        let lowered = ncl_compiler_front::lower_toplevel(&expanded).unwrap();
        assert!(!lowered.entry.blocks.iter().any(|block| {
            block
                .ops
                .iter()
                .any(|op| matches!(op.kind, ncl_ir::OpKind::TypeHint { .. }))
        }));
    }
}

/// The name of the type and of the variables that a type declaration gives.
fn typed(declaration: Declaration) -> (Literal, Vec<String>) {
    match declaration {
        Declaration::Type {
            type_specifier,
            names,
        } => (
            type_specifier.into_form(),
            names.into_iter().map(|name| name.name).collect(),
        ),
        other => panic!("expected Type, got {other:?}"),
    }
}

fn cl_literal(name: &str) -> Literal {
    Literal::Symbol(SymbolRef::interned("COMMON-LISP", name))
}

#[test]
fn nil_and_t_name_functions_but_not_variables() {
    let mut f = Fixture::new();
    let function_type = f.cl("FUNCTION");
    for (word, name) in [(Word::NIL, "NIL"), (Word::TRUE, "T")] {
        let expected = SymbolRef::interned("COMMON-LISP", name);
        let ftype = f.form("FTYPE", &[function_type, word]);
        assert!(
            matches!(parse_one(&mut f, ftype), Declaration::Ftype { name, .. } if name == expected)
        );
        let inline = f.form("INLINE", &[word]);
        assert!(
            matches!(parse_one(&mut f, inline), Declaration::Inline(names) if names == [expected.clone()])
        );
        let notinline = f.form("NOTINLINE", &[word]);
        assert!(
            matches!(parse_one(&mut f, notinline), Declaration::Notinline(names) if names == [expected.clone()])
        );
        let special = f.form("SPECIAL", &[word]);
        let form = declare(&mut f, &[special]);
        assert!(matches!(
            f.declarations(form),
            Err(FrontError::MalformedDeclaration { .. })
        ));
    }
    let number = f.form("INLINE", &[Word::fixnum(1)]);
    let form = declare(&mut f, &[number]);
    assert!(matches!(
        f.declarations(form),
        Err(FrontError::MalformedDeclaration { .. })
    ));
}

#[test]
fn a_type_that_is_not_a_plain_symbol_abbreviates_a_type_declaration() {
    let mut f = Fixture::new();
    let x = f.user("X");
    let compound = f.form("INTEGER", &[Word::fixnum(0), Word::fixnum(5)]);
    let specifier = f.list(&[compound, x]);
    let (datum, names) = typed(parse_one(&mut f, specifier));
    assert!(
        matches!(&datum, Literal::List(list) if list.elements().first() == Some(&cl_literal("INTEGER"))),
        "{datum:?}"
    );
    assert_eq!(names, ["X"]);

    let t = f.cl("T");
    for t in [Word::TRUE, t] {
        let specifier = f.list(&[t, x]);
        let (datum, names) = typed(parse_one(&mut f, specifier));
        assert_eq!(datum, Literal::T);
        assert_eq!(names, ["X"]);
    }
    let specifier = f.list(&[Word::NIL, x]);
    let (datum, names) = typed(parse_one(&mut f, specifier));
    assert_eq!(datum, Literal::Nil);
    assert_eq!(names, ["X"]);
}

#[test]
fn a_form_that_is_not_a_declare_form_has_no_declarations() {
    let mut f = Fixture::new();
    let other = f.form("LET", &[]);
    for form in [Word::NIL, other] {
        assert!(matches!(
            f.declarations(form),
            Err(FrontError::MalformedDeclaration { .. })
        ));
    }
}

/// Register a class descriptor of the short layout and return it.
fn class_object(f: &mut Fixture, name: &str) -> Word {
    let text = f.string(name);
    let class = make_simple_vector(&mut f.ctx, &f.runtime, &[text, Word::NIL, Word::NIL]).unwrap();
    f.runtime.define_class(&mut f.ctx, name, class).unwrap();
    class
}

#[test]
fn a_class_object_widens_the_declared_type_to_t() {
    let mut f = Fixture::new();
    // A descriptor of three fields is a condition class.
    class_object(&mut f, "NCL-MOP::CONDITION-CLASS");
    let class = class_object(&mut f, "INTEGER");
    let x = f.user("X");
    let type_name = f.cl("TYPE");
    for elements in [vec![class, x], vec![type_name, class, x]] {
        let specifier = f.list(&elements);
        let (datum, names) = typed(parse_one(&mut f, specifier));
        assert_eq!(datum, Literal::T);
        assert_eq!(names, ["X"]);
    }
    let ftype = f.form("FTYPE", &[class, x]);
    assert!(matches!(
        parse_one(&mut f, ftype),
        Declaration::Ftype { type_specifier, name }
            if type_specifier.form() == &Literal::T && name.name == "X"
    ));
}

#[test]
fn an_object_that_names_no_type_is_not_a_declaration() {
    let mut f = Fixture::new();
    class_object(&mut f, "STANDARD-CLASS");
    class_object(&mut f, "INTEGER");
    let x = f.user("X");
    let one = Word::fixnum(1);
    let text = f.string("INTEGER");
    let imitation =
        make_simple_vector(&mut f.ctx, &f.runtime, &[text, Word::NIL, Word::NIL]).unwrap();
    let heads = [
        one,
        text,
        imitation,
        make_simple_vector(&mut f.ctx, &f.runtime, &[]).unwrap(),
        f.list(&[one, one]),
        f.list(&[text]),
    ];
    for head in heads {
        let specifier = f.list(&[head, x]);
        let form = declare(&mut f, &[specifier]);
        assert!(matches!(
            f.declarations(form),
            Err(FrontError::MalformedDeclaration { .. })
        ));
    }
}
