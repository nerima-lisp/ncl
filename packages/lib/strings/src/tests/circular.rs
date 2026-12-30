use super::{Runtime, ThreadContext, Word, call_result};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn circular_bag_terminates() -> Result<(), Box<dyn std::error::Error>> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "tests::circular::circular_bag_child",
            "--ignored",
        ])
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(status) = child.try_wait()? {
            assert!(status.success(), "circular bag regression failed: {status}");
            return Ok(());
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            panic!("circular bag regression timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "run only through the bounded parent test"]
fn circular_bag_child() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let input = ncl_object::make_string(&mut ctx, &runtime, &['a'])?;
    let bag = ncl_object::make_cons(&mut ctx, &runtime, Word::character('a' as u32), Word::NIL)?;
    ncl_object::rplacd(&mut ctx, bag, bag)?;
    assert!(matches!(
        call_result(&runtime, &mut ctx, "STRING-TRIM", &[bag, input]),
        Err(ncl_object::ObjectError::TypeError)
    ));
    Ok(())
}
