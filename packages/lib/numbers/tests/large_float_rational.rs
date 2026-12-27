#![expect(clippy::unwrap_used, reason = "tests assert exact integer results")]
//! Exact conversion of large floating-point integers.

use ncl_object::{
    Bignum, FunctionObject, ObjectRef, Runtime, ThreadContext, Word, bignum_limbs, bignum_sign,
    classify_object, make_double,
};

#[test]
fn large_floats_convert_to_exact_integers() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let mut double_max = vec![0; 32];
    double_max[30] = 0xffff_f800;
    double_max[31] = 0xffff_ffff;
    let cases = [
        (2_f64.powi(127), vec![0, 0, 0, 0x8000_0000]),
        (1e39, vec![0, 0, 0x8943_a000, 0xf050_fe93, 2]),
        (1e60, vec![0, 0, 0, 0, 0x9a20_0000, 0x4f27_2617, 0x9f]),
        (f64::from(f32::MAX), vec![0, 0, 0, 0xffff_ff00]),
        (f64::MAX, double_max),
    ];
    for (magnitude, expected) in cases {
        for negative in [false, true] {
            let value = if negative { -magnitude } else { magnitude };
            for name in ["RATIONAL", "RATIONALIZE", "TRUNCATE", "FLOOR", "ROUND"] {
                let mut input: Word = make_double(&mut ctx, &runtime, value).unwrap().into();
                let root = ncl_object::push_root(&mut ctx, &mut input);
                let function = FunctionObject::try_from(
                    runtime.function(&mut ctx, "COMMON-LISP", name).unwrap(),
                )
                .unwrap();
                let actual = runtime.call_builtin(&mut ctx, function, &[input]).unwrap();
                let ObjectRef::Bignum(actual) = classify_object(&ctx, actual) else {
                    panic!("{name} {value}: expected bignum")
                };
                let actual = Bignum::from_word(actual);
                assert_eq!(
                    bignum_sign(&ctx, actual).unwrap(),
                    negative,
                    "{name} {value}"
                );
                assert_eq!(
                    bignum_limbs(&ctx, actual).unwrap(),
                    expected,
                    "{name} {value}"
                );
                assert!(ncl_object::pop_root(&mut ctx, root));
            }
        }
    }
}
