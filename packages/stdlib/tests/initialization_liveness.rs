//! Bounded child processes exercise registration with constrained heaps.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ncl_object::{ObjectError, Runtime, ThreadContext};

#[test]
fn registration_with_constrained_heap_finishes() -> Result<(), Box<dyn std::error::Error>> {
    if let Ok(size) = std::env::var("NCL_INIT_LIVENESS_HEAP") {
        let size: usize = size.parse()?;
        let mut config = Runtime::new()?.gc_config();
        config.dynamic_space_size = size;
        let runtime = Runtime::with_config(config)?;
        let mut ctx = ThreadContext::new();
        let result = ctx
            .register(&runtime)
            .and_then(|()| ncl_stdlib::register_all(&mut ctx, &runtime));
        return match result {
            Ok(()) | Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                Ok(())
            }
            Err(error) => Err(format!("unexpected registration result: {error:?}").into()),
        };
    }

    for size in [
        256 * 1024,
        512 * 1024,
        1024 * 1024,
        2 * 1024 * 1024,
        4 * 1024 * 1024,
        8 * 1024 * 1024,
    ] {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--exact", "registration_with_constrained_heap_finishes"])
            .env("NCL_INIT_LIVENESS_HEAP", size.to_string())
            .stdout(Stdio::null())
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(format!("heap size {size}: {status}").into());
                }
                break;
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(format!("registration timed out with heap size {size}").into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(())
}
