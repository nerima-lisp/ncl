use ncl_object::Word;

use super::common::{TestResult, context, expand_build};

#[test]
fn cleanup_catch_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("catch", false)
}

#[test]
fn cleanup_unwind_protect_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("unwind", false)
}

#[test]
fn cleanup_progv_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("progv", false)
}

#[test]
fn conditional_exit_cleanup_catch_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("catch", true)
}

fn cleanup_handler_regions(kind: &str, exiting: bool) -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(230);
    let f = fixture.user("F");
    let call = fixture.list(&[f]);
    let cleanup = match kind {
        "catch" => {
            let k = fixture.user("K");
            let tag = fixture.form("QUOTE", &[k]);
            fixture.form("CATCH", &[tag, call])
        }
        "unwind" => {
            let d = fixture.user("D");
            let after = fixture.list(&[d]);
            fixture.form("UNWIND-PROTECT", &[call, after])
        }
        "progv" => {
            let a = fixture.user("A");
            let symbols = fixture.list(&[a]);
            let symbols = fixture.form("QUOTE", &[symbols]);
            let values = fixture.list(&[Word::fixnum(1)]);
            let values = fixture.form("QUOTE", &[values]);
            fixture.form("PROGV", &[symbols, values, call])
        }
        _ => return Err("unknown test case".into()),
    };
    let input = if exiting {
        let o = fixture.user("O");
        let c = fixture.user("C");
        let exit = fixture.form("RETURN-FROM", &[o, Word::fixnum(1)]);
        let protected = fixture.form("IF", &[c, exit, Word::fixnum(2)]);
        let unwind = fixture.form("UNWIND-PROTECT", &[protected, cleanup]);
        fixture.form("BLOCK", &[o, unwind])
    } else {
        fixture.form("UNWIND-PROTECT", &[Word::fixnum(1), cleanup])
    };
    let (_, form) = expand_build(&mut builder, &mut fixture, id, input, "cleanup handler")?;
    let lowered = ncl_hir::lower::lower(&form.verify(builder.symbols())?)?;
    ncl_ir::verify(&lowered.entry).map_err(|errors| format!("invalid MIR: {errors:?}"))?;
    let regions = &lowered.entry.handler_regions;
    assert!(regions.len() >= 3);
    let unique = regions
        .iter()
        .map(|region| region.id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), regions.len());
    Ok(())
}
