use super::*;

#[test]
fn dispatch_eql_specializer_validates_vector_shape_and_tag() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    for (values, expected) in [
        (vec![], None),
        (vec![Word::fixnum(1)], None),
        (vec![Word::fixnum(2), Word::fixnum(42)], None),
        (
            vec![Word::fixnum(1), Word::fixnum(42)],
            Some(Word::fixnum(42)),
        ),
        (vec![Word::fixnum(1), Word::fixnum(42), Word::NIL], None),
    ] {
        let locals = values
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>();
        let values = scope.root_many(&locals);
        let vector = scope.make_simple_vector(&runtime, &values)?;
        assert_eq!(
            dispatch_eql_specializer(scope.context(), scope.get(vector).as_word())?,
            expected
        );
    }
    Ok(())
}
