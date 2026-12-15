//! Compatibility entry points for explicit garbage collection.
use ncl_runtime::Runtime;

#[test]
fn gc_accepts_options_and_runs_a_collection() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(let ((before (ncl-gc:gc-count))) (and (null (gc)) (> (ncl-gc:gc-count) before)))",
        "(let ((before (ncl-gc:gc-count))) (and (null (gc :full t :other 7)) (> (ncl-gc:gc-count) before)))",
        "(let ((x (list 1 2 3))) (gc :full t) (equal x '(1 2 3)))",
        "(let ((before (ncl-gc:gc-count))) (and (null (sb-ext:gc)) (> (ncl-gc:gc-count) before)))",
        "(eq (symbol-function 'sb-ext:gc) (symbol-function 'ncl-gc::gc))",
    ] {
        let result = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(result), "T", "{source}");
    }
}
