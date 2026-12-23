//! Integration tests for MAP and CONCATENATE result types under GC stress.

use ncl_runtime::Runtime;

#[test]
fn result_type_specifiers_survive_gc_stress_and_strict_forwarding() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(deftype map-result-pair () '(vector t 2))",
        "(defparameter *map-result-source* \
           (make-array 2 :adjustable t :initial-contents (list \"a\" \"b\")))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let results = [
        (
            "(map 'map-result-pair #'copy-seq *map-result-source*)",
            "#(\"a\" \"b\")",
        ),
        (
            "(concatenate 'list *map-result-source* (list \"c\"))",
            "(\"a\" \"b\" \"c\")",
        ),
        (
            "(handler-case (map 'null #'copy-seq *map-result-source*) \
               (type-error (c) (type-error-datum c)))",
            "(\"a\" \"b\")",
        ),
    ]
    .map(|(form, expected)| {
        let actual = runtime
            .eval(form)
            .map(|value| runtime.format_result(value))
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        (form, actual, expected)
    });
    runtime.set_gc_stress(false);
    for (form, actual, expected) in results {
        assert_eq!(actual, expected, "{form}");
    }
}
