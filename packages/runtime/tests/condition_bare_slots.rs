//! Bare condition slots have the same position as parenthesized slot names.
use ncl_runtime::Runtime;

#[test]
fn bare_and_parenthesized_slots_preserve_following_slot_position() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for mask in 0..8 {
        let slots = ["a", "b", "c"]
            .iter()
            .enumerate()
            .map(|(index, name)| {
                if mask & (1 << index) == 0 {
                    (*name).to_owned()
                } else {
                    format!("({name})")
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let source = format!(
            "(define-condition bare-slots-{mask} (condition) ({slots} (observed :initarg :observed :reader observed-{mask})))"
        );
        runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        let read = format!("(observed-{mask} (make-condition 'bare-slots-{mask} :observed 42))");
        let value = runtime
            .eval(&read)
            .unwrap_or_else(|error| panic!("{read}: {error}"));
        assert_eq!(value.as_fixnum(), Some(42), "{source}");
    }
    assert!(
        runtime
            .eval("(define-condition invalid-slot (condition) (42))")
            .is_err()
    );
}
