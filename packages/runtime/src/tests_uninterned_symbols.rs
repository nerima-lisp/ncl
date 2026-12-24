use super::Runtime;
use ncl_object::{HeapRootedWord, Word};

fn runtime() -> Runtime {
    Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"))
}

fn evaluate(runtime: &mut Runtime, source: &str) -> Word {
    runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"))
}

#[test]
fn quoted_uninterned_symbols_are_uninterned_and_distinct() {
    let mut runtime = runtime();

    let first = evaluate(&mut runtime, "(quote #:alpha)");
    let first = HeapRootedWord::new(&runtime.context, first)
        .unwrap_or_else(|error| panic!("first symbol root: {error}"));
    assert_eq!(
        ncl_object::symbol_package(&runtime.context, first.get()),
        Ok(Word::NIL)
    );
    let first_name = ncl_object::symbol_name(&runtime.context, first.get())
        .unwrap_or_else(|error| panic!("first symbol name: {error}"));
    assert_eq!(runtime.format_result(first_name), "\"ALPHA\"");

    let second = evaluate(&mut runtime, "(quote #:alpha)");
    let second = HeapRootedWord::new(&runtime.context, second)
        .unwrap_or_else(|error| panic!("second symbol root: {error}"));
    assert_ne!(first.get(), second.get());

    let same_form_distinct_literals =
        evaluate(&mut runtime, "(eq (quote #:alpha) (quote #:alpha))");
    assert_eq!(runtime.format_result(same_form_distinct_literals), "NIL");

    let same_reader_symbol = evaluate(
        &mut runtime,
        "(let ((symbols '(#1=#:alpha #1#))) (eq (car symbols) (cadr symbols)))",
    );
    assert_eq!(runtime.format_result(same_reader_symbol), "T");

    let shared_across_functions = evaluate(
        &mut runtime,
        "(let ((left (lambda () (quote #1=#:alpha))) \
                   (right (lambda () (quote #1#)))) \
               (eq (funcall left) (funcall right)))",
    );
    assert_eq!(runtime.format_result(shared_across_functions), "T");
}

#[test]
fn eval_keeps_the_identity_of_uninterned_symbols() {
    let mut runtime = runtime();

    // CLHS EVAL: a quoted object in the form is the value, not a copy of it.
    let same = evaluate(
        &mut runtime,
        "(let ((s (gensym))) (eq s (eval (list 'quote s))))",
    );
    assert_eq!(same, Word::TRUE);

    let called = evaluate(
        &mut runtime,
        "(let ((s (gensym))) (eval (list 'defun s '() 1)) (funcall s))",
    );
    assert_eq!(called, Word::fixnum(1));
}
