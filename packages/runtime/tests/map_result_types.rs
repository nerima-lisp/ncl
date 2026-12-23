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
            "(map '(or null (and list (cons t (cons t null)))) #'copy-seq *map-result-source*)",
            "(\"a\" \"b\")",
        ),
        (
            "(handler-case \
                 (map '(or (vector t 5) (vector t 7)) #'copy-seq *map-result-source*) \
               (type-error (c) (type-error-expected-type c)))",
            "(OR (INTEGER 5 5) (INTEGER 7 7))",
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
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        (form, runtime.format_result(value), expected)
    });
    runtime.set_gc_stress(false);
    for (form, actual, expected) in results {
        assert_eq!(actual, expected, "{form}");
    }
}
