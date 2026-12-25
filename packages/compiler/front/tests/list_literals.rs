//! Lists as literals: one chain of conses is one datum, however long it is.

use ncl_compiler_front::form::{UninternedTable, literal};
use ncl_compiler_front::{Expr, FrontError, Literal, lower_toplevel};
use ncl_ir::{Constant, StructureKind};
use ncl_object::{
    HeapRootedWord, Runtime, ThreadContext, Word, make_cons, make_value_cell, rplacd, with_roots,
};

const LONG: usize = 200_000;

fn numbers(range: std::ops::Range<i64>) -> Vec<Literal> {
    range.map(Literal::fixnum).collect()
}

/// Convert the list of `elements` that ends in `tail`.
fn convert(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    elements: &[Word],
    tail: Word,
) -> Result<Literal, FrontError> {
    let list = with_roots(ctx, elements, |ctx, elements| {
        let mut list = tail;
        for element in elements.iter().rev() {
            list = make_cons(ctx, runtime, **element, list)?;
        }
        Ok(list)
    })
    .unwrap_or_else(|error| panic!("list: {error:?}"));
    let mut table = UninternedTable::new(ctx);
    literal(ctx, runtime, &mut table, list)
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    (runtime, ctx)
}

#[test]
fn a_list_literal_joins_a_list_tail_and_drops_an_empty_chain() {
    let whole = Literal::list(numbers(0..3), Literal::T);
    assert_eq!(
        Literal::list(numbers(0..1), Literal::list(numbers(1..3), Literal::T)),
        whole
    );
    assert_eq!(Literal::list(Vec::new(), whole.clone()), whole);
    assert_eq!(Literal::list(Vec::new(), Literal::Nil), Literal::Nil);
    let Literal::List(list) = whole else {
        panic!("three elements are a list");
    };
    assert_eq!(list.elements(), numbers(0..3));
    assert_eq!(list.tail(), &Literal::T);
    assert_eq!(list.parts().count(), 4);
}

#[test]
fn only_a_proper_list_has_list_elements() {
    let proper = Literal::list(numbers(0..2), Literal::Nil);
    assert_eq!(proper.list_elements().map(|items| items.len()), Some(2));
    assert_eq!(Literal::Nil.list_elements(), Some(Vec::new()));
    assert_eq!(
        Literal::list(numbers(0..2), Literal::T).list_elements(),
        None
    );
    assert_eq!(Literal::T.list_elements(), None);
    assert!(!proper.is_self_evaluating());
}

#[test]
fn a_long_list_is_converted_and_lowered_as_one_constant() {
    let (runtime, mut ctx) = context();
    let elements = vec![Word::fixnum(7); LONG];
    let datum = convert(&mut ctx, &runtime, &elements, Word::TRUE)
        .unwrap_or_else(|error| panic!("literal: {error:?}"));
    assert_eq!(
        datum,
        Literal::list(vec![Literal::fixnum(7); LONG], Literal::T)
    );
    let lowered =
        lower_toplevel(&Expr::Constant(datum)).unwrap_or_else(|error| panic!("lower: {error:?}"));
    let lists = lowered
        .entry
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::Structure {
                kind: StructureKind::List,
                elements,
            } => Some(elements.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(lists, [LONG + 1]);
}

#[test]
fn an_unsupported_object_is_rejected_anywhere_in_a_list() {
    let (runtime, mut ctx) = context();
    let cell = make_value_cell(&mut ctx, &runtime, Word::NIL)
        .and_then(|cell| HeapRootedWord::new(&ctx, cell))
        .unwrap_or_else(|error| panic!("cell: {error:?}"));
    let one = Word::fixnum(1);
    for position in 0..3 {
        let mut words = [one, one, Word::NIL];
        words[position] = cell.get();
        let [first, second, tail] = words;
        assert_eq!(
            convert(&mut ctx, &runtime, &[first, second], tail),
            Err(FrontError::UnsupportedLiteral),
            "position {position}"
        );
    }
}

#[test]
fn conses_that_form_a_circle_are_rejected() {
    let (runtime, mut ctx) = context();
    for (before, around) in [(0_usize, 1_usize), (0, 5), (1, 1), (3, 1), (2, 9), (9, 4)] {
        let mut conses = Vec::new();
        for _ in 0..before + around {
            let next = conses.last().map_or(Word::NIL, HeapRootedWord::get);
            let cons = make_cons(&mut ctx, &runtime, Word::TRUE, next)
                .and_then(|cons| HeapRootedWord::new(&ctx, cons))
                .unwrap_or_else(|error| panic!("cons: {error:?}"));
            conses.push(cons);
        }
        let (Some(last), Some(entry), Some(head)) =
            (conses.first(), conses.get(around - 1), conses.last())
        else {
            panic!("a circle has conses");
        };
        rplacd(&mut ctx, last.get(), entry.get())
            .unwrap_or_else(|error| panic!("circle: {error:?}"));
        let mut table = UninternedTable::new(&mut ctx);
        assert_eq!(
            literal(&mut ctx, &runtime, &mut table, head.get()),
            Err(FrontError::UnsupportedLiteral),
            "{before} conses before a circle of {around}"
        );
    }
}
