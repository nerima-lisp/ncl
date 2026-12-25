//! Sequence functions compare with `eql` when no `:test` is given.

use ncl_runtime::Runtime;

#[test]
fn separately_made_numbers_match() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = "(let* ((f (+ 0.5d0 1)) (r (/ 1 3)) (c (complex 1/2 3)) (b (expt 10 30))
                         (s (list 1.5d0 1/3 (complex 1/2 3) (expt 10 30))))
                    (list (count f s) (count r s) (count c s) (count b s)
                          (position c s) (find b (coerce s 'vector))
                          (search (list f r) s) (mismatch (list f r c b) s)
                          (count (list 1) (list (list 1)))))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(
        runtime.format_result(value),
        "(1 1 1 1 2 1000000000000000000000000000000 0 NIL 0)"
    );
}
