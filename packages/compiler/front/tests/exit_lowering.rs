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
