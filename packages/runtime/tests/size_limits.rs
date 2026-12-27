//! A size beyond the heap signals STORAGE-CONDITION and leaves the runtime usable.

use ncl_runtime::Runtime;

/// The largest fixnum, and two sizes that fit a machine word but not a heap.
const OVERSIZED: [&str; 3] = [
    "4611686018427387903",
    "1000000000000000000",
    "1000000000000",
];

/// Every entry that sizes an allocation from its input. `@N@` is the size.
const REQUESTS: &[&str] = &[
    "(make-string @N@)",
    "(make-sequence 'string @N@)",
    "(make-hash-table :size @N@)",
    r#"(format nil "~@N@a" 'x)"#,
    r#"(format nil "~@N@s" 'x)"#,
    r#"(format nil "~,,@N@a" 'x)"#,
    r#"(format nil "~,,@N@@a" 'x)"#,
    r#"(format nil "~v,v<a~>" @N@ @N@)"#,
    r#"(format nil "~v,v<a~;b~>" @N@ @N@)"#,
    r#"(format nil "~@N@d" 1)"#,
    r#"(format nil "~@N@b" 1)"#,
    r#"(format nil "~10,@N@r" 1)"#,
    r#"(format nil "~@N@d" 'x)"#,
    r#"(format nil "~@N@e" 1.5)"#,
    r#"(format nil "~,,@N@e" 1.5)"#,
    r#"(format nil "~@N@g" 1.5)"#,
    r#"(format nil "~,,@N@g" 1.5)"#,
    r#"(format nil "~10,@N@$" 1.5)"#,
    r#"(format nil "~,,@N@$" 1.5)"#,
    r#"(format nil "~@N@%")"#,
    r#"(format nil "~@N@~")"#,
    r#"(format nil "~@N@|")"#,
    r#"(format nil "~@N@&")"#,
    r#"(format nil "~@N@t")"#,
    r#"(format nil "~@N@@t")"#,
    r#"(format nil "~(~@N@%~)")"#,
    r#"(let ((*print-pretty* t)) (format nil "~<~@N@:t~:>" nil))"#,
    r#"(let ((*print-pretty* t)) (format nil "~<~@N@I~:@_a~:>" nil))"#,
    r##"(read-from-string "#@N@(a)")"##,
    r##"(read-from-string "#@N@*1")"##,
    "(with-output-to-string (s) (let ((*print-pretty* t)) \
     (pprint-logical-block (s nil) (pprint-tab :line @N@ 1 s))))",
    "(with-output-to-string (s) (let ((*print-pretty* t)) \
     (pprint-logical-block (s nil) (pprint-indent :block @N@ s) \
     (pprint-newline :mandatory s) (write-string \"a\" s))))",
    // The expander allocates the offset, so only EVAL has a handler around it.
    "(eval '(defstruct (v (:type vector) (:initial-offset @N@)) a))",
];

#[test]
fn oversized_requests_signal_storage_conditions() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut failures = Vec::new();
    for request in REQUESTS {
        for size in OVERSIZED {
            let request = request.replace("@N@", size);
            let form = format!("(handler-case {request} (storage-condition () :sc))");
            match runtime.eval(&form) {
                Ok(result) => {
                    let printed = runtime.format_result(result);
                    if printed != ":SC" {
                        failures.push(format!("{form} returned {printed}"));
                    }
                }
                Err(error) => failures.push(format!("{form} failed: {error:?}")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let result = runtime.eval("(+ 1 2)")?;
    assert_eq!(runtime.format_result(result), "3");
    Ok(())
}

fn printed(form: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval(form)?;
    Ok(runtime.format_result(result))
}

/// Every write fits by itself, so only the running total refuses the last one.
#[test]
fn output_that_outgrows_the_heap_signals_a_storage_condition()
-> Result<(), Box<dyn std::error::Error>> {
    let form = r#"(handler-case (format nil "~16777216%x") (storage-condition () :sc))"#;
    assert_eq!(printed(form)?, ":SC");
    Ok(())
}

#[test]
fn a_rehash_beyond_the_heap_signals_a_storage_condition() -> Result<(), Box<dyn std::error::Error>>
{
    let form = "(handler-case (let ((h (make-hash-table :size 1 :rehash-size 1000000000000))) \
                (dotimes (i 10) (setf (gethash i h) i))) (storage-condition () :sc))";
    assert_eq!(printed(form)?, ":SC");
    Ok(())
}

#[test]
fn a_suppressed_bit_vector_is_not_built() -> Result<(), Box<dyn std::error::Error>> {
    let form = r##"(let ((*read-suppress* t)) (read-from-string "#*101"))"##;
    assert_eq!(printed(form)?, "NIL");
    Ok(())
}
