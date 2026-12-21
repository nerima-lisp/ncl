//! COMPLEX preserves rational components and coerces mixed floating components.
use ncl_runtime::Runtime;

#[test]
fn complex_constructor_and_consumers() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(let ((z '#.(complex -1/2 1))) (and (eql (realpart z) -1/2) (eql (imagpart z) 1)))",
        "(let ((z (complex 1 1))) (and (eql (realpart z) 1) (eql (imagpart z) 1)))",
        "(eql (complex -1/2 0) -1/2)",
        "(eql (realpart (complex -1/2 0)) -1/2)",
        "(eql (imagpart (complex -1/2 0)) 0)",
        "(eql (complex 1 0/2) 1)",
        "(let ((z (complex 123456789012345678901234567890 1))) (and (= (realpart z) 123456789012345678901234567890) (eql (imagpart z) 1)))",
        "(let ((z (complex 1 123456789012345678901234567890))) (and (eql (realpart z) 1) (= (imagpart z) 123456789012345678901234567890)))",
        "(let ((z (complex 123456789012345678901234567890 1.0))) (and (floatp (realpart z)) (eql (imagpart z) 1.0)))",
        "(let ((z (complex 1.0 123456789012345678901234567890))) (and (eql (realpart z) 1.0) (floatp (imagpart z))))",
        "(eql (complex 1) 1)",
        "(let ((z (complex 1 0.0))) (and (complexp z) (eql (realpart z) 1.0) (eql (imagpart z) 0.0)))",
        "(let ((z (complex 1.0))) (and (complexp z) (eql (realpart z) 1.0) (eql (imagpart z) 0.0)))",
        "(let ((z (complex -1/2 1.0))) (and (eql (realpart z) -0.5) (eql (imagpart z) 1.0)))",
        "(let ((z (complex 1.0 -1/2))) (and (eql (realpart z) 1.0) (eql (imagpart z) -0.5)))",
        "(let ((z (complex -1/2 1))) (and (typep z 'complex) (= (+ z 1) #C(1/2 1)) (stringp (write-to-string z))))",
        "(let ((z (complex -1/2 1))) (and (plusp (phase z)) (= (conjugate z) #C(-1/2 -1))))",
        "(and (eql (realpart 1.0) 1.0) (eql (imagpart 1.0) 0.0))",
        "(and (eql (conjugate -1/2) -1/2) (plusp (phase -1/2)))",
        "(let ((z (cis 0))) (and (eql (realpart z) 1.0) (eql (imagpart z) 0.0)))",
    ] {
        let form = format!("(if {source} 1 0)");
        let value = runtime
            .eval(&form)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
    for source in [
        "(complex nil 1)",
        "(complex 1 nil)",
        "(complex #C(1 1) 1)",
        "(complex 1 #C(1 1))",
        "(realpart nil)",
        "(imagpart nil)",
        "(conjugate nil)",
        "(phase nil)",
        "(cis nil)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
    let denominator = format!("1{}", "0".repeat(400));
    let numerator = format!("1{}1", "0".repeat(399));
    let source = format!("(if (eql (realpart (complex {numerator}/{denominator} 1.0)) 1.0) 1 0)");
    let value = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(value.as_fixnum(), Some(1));
    let source = "(if (eql (realpart (complex 2582249878086908876343246170761950825682317705590091112401283002575788089215446117995004864340738840188222310738458312705/2582249878086908589655919172003011874329705792829223512830659356540647622016841194629645353280137831435903171972747493376 1.0d0)) 1.0000000000000002d0) 1 0)";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(value.as_fixnum(), Some(1));
    let source = format!(
        "(handler-case (realpart (complex {denominator} 1.0d0)) (floating-point-overflow () 1))"
    );
    let value = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(value.as_fixnum(), Some(1));
    let source = format!(
        "(handler-case (imagpart (complex 1.0d0 {denominator})) (floating-point-overflow () 1))"
    );
    let value = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}
