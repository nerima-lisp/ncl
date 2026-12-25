//! List literals keep one flat shape in the HIR.

use ncl_hir::{Literal, NumberLiteral};

fn numbers(range: std::ops::Range<i64>) -> Vec<Literal> {
    range
        .map(|value| Literal::Number(NumberLiteral::Fixnum(value)))
        .collect()
}

#[test]
fn a_list_literal_joins_a_list_tail_and_drops_an_empty_chain() {
    let whole = Literal::list(numbers(0..3), Literal::True);
    assert_eq!(
        Literal::list(numbers(0..1), Literal::list(numbers(1..3), Literal::True)),
        whole
    );
    assert_eq!(Literal::list(Vec::new(), whole.clone()), whole);
    assert_eq!(Literal::list(Vec::new(), Literal::Nil), Literal::Nil);
    let Literal::List(list) = whole else {
        panic!("three elements are a list");
    };
    assert_eq!(list.elements(), numbers(0..3));
    assert_eq!(list.tail(), &Literal::True);
    assert_eq!(list.parts().count(), 4);
}
