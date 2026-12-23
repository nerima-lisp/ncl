//! Regression for the readtable held by `ReadOptions`.

use ncl_object::{Runtime, ThreadContext};
use ncl_reader::{ReadError, ReadOptions};

#[test]
fn read_options_readtable_follows_a_moving_collection() -> Result<(), ReadError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let options = ReadOptions::standard(&mut ctx, &runtime)?;
    let before = options.readtable().object().as_word();

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.collect(true)?;

    assert_ne!(options.readtable().object().as_word(), before);
    options.readtable().case_mode(&ctx)?;
    Ok(())
}
