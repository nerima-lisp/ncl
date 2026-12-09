use super::*;
use ncl_sys::{Thread, Word, alloc_code, invoke_entry, publish_code, write_code};

#[test]
fn unbound_is_sent_to_the_cons_slow_path() -> Result<(), Box<dyn std::error::Error>> {
    let mut assembler = Assembler::new();
    let slow = assembler.new_label();
    // check-added-lines: allow(unbound) test the sentinel that shares the cons lowtag.
    move_immediate(&mut assembler, Reg(16), Word::UNBOUND.bits())?;
    emit_cons_tag_guard(&mut assembler, slow)?;
    move_immediate(&mut assembler, Reg(0), 0)?;
    emit(&mut assembler, Inst::Ret { rn: Reg(30) })?;
    bind(&mut assembler, slow)?;
    move_immediate(&mut assembler, Reg(0), 1)?;
    emit(&mut assembler, Inst::Ret { rn: Reg(30) })?;
    let bytes = assembler.finish()?.bytes;
    let mut code = alloc_code(bytes.len()).map_err(|error| format!("{error:?}"))?;
    write_code(&mut code, 0, &bytes).map_err(|error| format!("{error:?}"))?;
    publish_code(&mut code).map_err(|error| format!("{error:?}"))?;
    let mut thread = Thread::new();
    let (value, _) = invoke_entry(&code, 0, &raw mut thread, 0, [0; 4], 0);
    // check-added-lines: allow(panic) test-only assertion.
    assert_eq!(value, 1);
    Ok(())
}
