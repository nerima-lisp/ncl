//! Control forms that leave blocks no path reaches.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::lower_toplevel;
use ncl_ir::verify;
use ncl_object::Word;

fn assert_lowers_to_verified_functions(fx: &mut Fixture, form: Word) {
    let expr = fx.expand(form).expect("expand fixture");
    let lowered = lower_toplevel(&expr).expect("lower fixture");
    for function in std::iter::once(&lowered.entry).chain(&lowered.nested) {
        if let Err(errors) = verify(function) {
            panic!("{} does not verify: {errors:?}\n{function}", function.name);
        }
    }
}

/// `(let ((x 1)) body x)`, so that `x` is a value defined in the entry block.
fn with_x(fx: &mut Fixture, body: Word) -> Word {
    let variable = fx.user("X");
    let binding = fx.list(&[variable, Word::fixnum(1)]);
    let bindings = fx.list(&[binding]);
    fx.form("LET", &[bindings, body, variable])
}

#[test]
fn dead_tag_using_an_outer_variable_verifies() {
    let mut fx = Fixture::new();
    let variable = fx.user("X");
    let dead = fx.user("DEAD");
    let out = fx.user("OUT");

    let leave = fx.form("GO", &[out]);
    let read = fx.form("PRINT", &[variable]);
    let tagbody = fx.form("TAGBODY", &[leave, dead, read, out]);
    let form = with_x(&mut fx, tagbody);

    assert_lowers_to_verified_functions(&mut fx, form);
}

#[test]
fn dead_tag_after_return_from_verifies_across_unwind_protect() {
    let mut fx = Fixture::new();
    let block_name = fx.user("B");
    let variable = fx.user("X");
    let tag = fx.user("END");

    let assign = fx.form("SETQ", &[variable, Word::fixnum(2)]);
    let protect = fx.form("UNWIND-PROTECT", &[Word::fixnum(1), Word::fixnum(2)]);
    let leave = fx.form("RETURN-FROM", &[block_name]);
    let tagbody = fx.form("TAGBODY", &[assign, protect, leave, tag]);
    let block = fx.form("BLOCK", &[block_name, tagbody]);
    let form = with_x(&mut fx, block);

    assert_lowers_to_verified_functions(&mut fx, form);
}

#[test]
fn unreached_handler_region_is_dropped_with_its_blocks() {
    let mut fx = Fixture::new();
    let block_name = fx.user("B");
    let tag = fx.user("T");

    let leave = fx.form("RETURN-FROM", &[block_name]);
    let caught = fx.form("CATCH", &[tag, Word::fixnum(1)]);
    let inner = fx.form("UNWIND-PROTECT", &[caught, Word::fixnum(2)]);
    let block = fx.form("BLOCK", &[block_name, leave, inner]);
    let form = with_x(&mut fx, block);

    assert_lowers_to_verified_functions(&mut fx, form);
}

#[test]
fn a_go_out_of_unwind_protect_is_found_inside_every_form() {
    let mut fx = Fixture::new();
    let tag = fx.user("TOP");
    let flag = fx.user("V");
    let local = fx.user("F");
    let one = Word::fixnum(1);
    let leave = fx.form("GO", &[tag]);
    let protected = fx.form("UNWIND-PROTECT", &[leave, one]);

    let lambda = fx.cl("LAMBDA");
    let lambda = fx.list(&[lambda, Word::NIL, protected]);
    let function = fx.form("FUNCTION", &[lambda]);
    let definition = fx.list(&[local, Word::NIL, protected]);
    let definitions = fx.list(&[definition]);
    let binding = fx.list(&[flag, protected]);
    let bindings = fx.list(&[binding]);
    let empty = fx.list(&[]);
    let execute = fx.cl("EVAL");
    let situation = fx.list(&[execute]);

    let wrappers = [
        fx.list(&[lambda]),
        fx.list(&[lambda, protected]),
        function,
        fx.form("FLET", &[definitions, one]),
        fx.form("LABELS", &[empty, protected]),
        fx.form("LOCALLY", &[protected]),
        fx.form("MACROLET", &[empty, protected]),
        fx.form("SYMBOL-MACROLET", &[empty, protected]),
        fx.form("LET", &[bindings, one]),
        fx.form("SETQ", &[flag, protected]),
        fx.form("IF", &[one, one, protected]),
        fx.form("BLOCK", &[tag, protected]),
        fx.form("EVAL-WHEN", &[situation, protected]),
        fx.form("TAGBODY", &[protected]),
        fx.form("CATCH", &[one, protected]),
        fx.form("PROGV", &[one, one, protected]),
        fx.form("RETURN-FROM", &[tag, protected]),
        fx.form("THROW", &[one, protected]),
        fx.form("MULTIPLE-VALUE-CALL", &[one, protected]),
        fx.form("MULTIPLE-VALUE-PROG1", &[one, protected]),
        fx.form("THE", &[Word::TRUE, protected]),
        fx.form("LOAD-TIME-VALUE", &[protected]),
    ];
    for wrapper in wrappers {
        let tagbody = fx.form("TAGBODY", &[tag, wrapper]);
        let form = fx.form("BLOCK", &[tag, tagbody]);
        let expr = fx.expand(form).expect("expand fixture");
        let lowered = lower_toplevel(&expr).expect("lower fixture");
        for function in std::iter::once(&lowered.entry).chain(&lowered.nested) {
            assert!(verify(function).is_ok(), "{}", function.name);
        }
    }
}
