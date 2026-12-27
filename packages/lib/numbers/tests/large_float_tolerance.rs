#![expect(clippy::unwrap_used, reason = "tests assert exact rationalization")]
//! Rationalization of large floats with explicit tolerance.
use ncl_object::{
    Bignum, FunctionObject, ObjectRef, Runtime, ThreadContext, Word, bignum_limbs, bignum_sign,
    classify_object, make_double,
};

#[test]
fn large_rationalize_with_tolerance() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let function = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "NCL-EXT", "RATIONALIZE-WITHIN")
            .unwrap(),
    )
    .unwrap();
    for value in [1e39, -1e39] {
        let mut input: Word = make_double(&mut ctx, &runtime, value).unwrap().into();
        let input_root = ncl_object::push_root(&mut ctx, &mut input);
        let mut tolerance: Word = make_double(&mut ctx, &runtime, 0.0).unwrap().into();
        let tolerance_root = ncl_object::push_root(&mut ctx, &mut tolerance);
        let result = runtime
            .call_builtin(&mut ctx, function, &[input, tolerance])
            .unwrap();
        let ObjectRef::Bignum(result) = classify_object(&ctx, result) else {
            panic!("expected bignum")
        };
        let result = Bignum::from_word(result);
        assert_eq!(bignum_sign(&ctx, result).unwrap(), value.is_sign_negative());
        assert_eq!(
            bignum_limbs(&ctx, result).unwrap(),
            [0, 0, 0x8943_a000, 0xf050_fe93, 2]
        );
        tolerance = make_double(&mut ctx, &runtime, 5e38).unwrap().into();
        let result = runtime
            .call_builtin(&mut ctx, function, &[input, tolerance])
            .unwrap();
        let ObjectRef::Bignum(result) = classify_object(&ctx, result) else {
            panic!("expected bignum")
        };
        let result = Bignum::from_word(result);
        assert_eq!(bignum_sign(&ctx, result).unwrap(), value.is_sign_negative());
        assert_eq!(
            bignum_limbs(&ctx, result).unwrap(),
            [0, 0, 0xc4a1_d000, 0x7828_7f49, 1]
        );
        tolerance = make_double(&mut ctx, &runtime, 1e39).unwrap().into();
        assert_eq!(
            runtime
                .call_builtin(&mut ctx, function, &[input, tolerance])
                .unwrap()
                .as_fixnum(),
            Some(0)
        );
        for invalid in [-1.0, f64::INFINITY, f64::NAN] {
            tolerance = make_double(&mut ctx, &runtime, invalid).unwrap().into();
            assert_eq!(
                runtime.call_builtin(&mut ctx, function, &[input, tolerance]),
                Err(ncl_object::ObjectError::TypeError)
            );
        }
        assert!(ncl_object::pop_root(&mut ctx, tolerance_root));
        assert!(ncl_object::pop_root(&mut ctx, input_root));
    }
}
