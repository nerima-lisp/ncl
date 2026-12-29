use super::{ObjectError, ThreadContext, Word, simple_vector_ref};
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::hash::BuildHasher;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

pub struct OpenFile {
    pub file: Arc<File>,
    pub io: Mutex<VecDeque<u8>>,
}

impl OpenFile {
    pub fn queue(&self) -> MutexGuard<'_, VecDeque<u8>> {
        self.io.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Handles {
    epoch: i64,
    next: i64,
    files: HashMap<i64, Arc<OpenFile>>,
}

fn handles() -> &'static Mutex<Handles> {
    static TABLE: OnceLock<Mutex<Handles>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let epoch =
            i64::try_from(RandomState::new().hash_one(0_u8) & ((1_u64 << 60) - 1)).unwrap_or(0);
        Mutex::new(Handles {
            epoch,
            next: 0,
            files: HashMap::new(),
        })
    })
}

pub fn insert(file: File) -> Result<(i64, i64), ObjectError> {
    let mut table = handles().lock().map_err(|_| ObjectError::Layout)?;
    let id = table.next;
    table.next = id
        .checked_add(1)
        .filter(|next| *next < (1_i64 << 60))
        .ok_or(ObjectError::Layout)?;
    table.files.insert(
        id,
        Arc::new(OpenFile {
            file: Arc::new(file),
            io: Mutex::new(VecDeque::new()),
        }),
    );
    Ok((table.epoch, id))
}

fn key(ctx: &ThreadContext, state: Word) -> Result<(i64, i64), ObjectError> {
    let epoch = simple_vector_ref(ctx, state, super::FILE_EPOCH)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    let id = simple_vector_ref(ctx, state, super::FILE_ID)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    Ok((epoch, id))
}

pub fn get(ctx: &ThreadContext, state: Word) -> Result<Arc<OpenFile>, ObjectError> {
    let (epoch, id) = key(ctx, state)?;
    lookup(epoch, id)
}

fn lookup(epoch: i64, id: i64) -> Result<Arc<OpenFile>, ObjectError> {
    let table = handles().lock().map_err(|_| ObjectError::Layout)?;
    if epoch != table.epoch {
        return Err(ObjectError::TypeError);
    }
    table.files.get(&id).cloned().ok_or(ObjectError::TypeError)
}

pub fn remove(epoch: i64, id: i64) -> Result<(), ObjectError> {
    let file = {
        let mut table = handles().lock().map_err(|_| ObjectError::Layout)?;
        if epoch != table.epoch {
            return Err(ObjectError::TypeError);
        }
        table.files.remove(&id).ok_or(ObjectError::TypeError)?
    };
    drop(file);
    Ok(())
}

pub fn close(ctx: &ThreadContext, state: Word) -> Result<(), ObjectError> {
    let (epoch, id) = key(ctx, state)?;
    remove(epoch, id)
}

#[cfg(test)]
mod tests {
    use super::{insert, lookup, remove};

    #[cfg(target_os = "linux")]
    #[test]
    fn poisoned_table_rejects_new_file_streams() {
        const CHILD: &str = "NCL_POISONED_HANDLE_TABLE_CHILD";
        let expected_parent = std::env::var(CHILD).ok();
        let is_child = expected_parent.is_some_and(|expected| {
            let status = std::fs::read_to_string("/proc/self/status")
                .unwrap_or_else(|error| panic!("process status: {error}"));
            status
                .lines()
                .find_map(|line| line.strip_prefix("PPid:"))
                .is_some_and(|parent| parent.trim() == expected)
                && expected
                    .parse::<u32>()
                    .ok()
                    .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/exe")).ok())
                    .zip(std::env::current_exe().ok())
                    .is_some_and(|(parent, current)| parent == current)
        });
        if is_child {
            let runtime =
                ncl_object::Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
            let mut ctx = ncl_object::ThreadContext::new();
            let path =
                std::env::current_exe().unwrap_or_else(|error| panic!("executable: {error}"));
            let file = std::fs::File::open(path).unwrap_or_else(|error| panic!("open: {error}"));
            let worker = std::thread::spawn(|| {
                let _guard = super::handles()
                    .lock()
                    .unwrap_or_else(|error| panic!("lock: {error}"));
                panic!("poison the isolated handle table");
            });
            assert!(worker.join().is_err());
            let attributes = super::super::FileAttributes {
                pathname: ncl_object::Word::NIL,
                direction: ncl_object::Word::NIL,
                element_type: ncl_object::Word::NIL,
                external_format: ncl_object::Word::NIL,
            };
            let spec = super::super::FileStreamSpec {
                path: "isolated",
                kind: super::super::StreamKind::FileInput,
                closed: false,
                position: 0,
                element: 0,
                contents: &[],
                interactive: false,
                file: Some(file),
            };
            assert!(matches!(
                super::super::make_file_stream(&mut ctx, &runtime, attributes, spec),
                Err(ncl_object::ObjectError::Layout)
            ));
            println!("poisoned table rejected file stream");
            return;
        }
        let mut child = std::process::Command::new(
            std::env::current_exe().unwrap_or_else(|error| panic!("executable: {error}")),
        )
        .args([
            "--exact",
            "file::handles::tests::poisoned_table_rejects_new_file_streams",
        ])
        .env(CHILD, std::process::id().to_string())
        .arg("--nocapture")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("spawn: {error}"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(status) = child
                .try_wait()
                .unwrap_or_else(|error| panic!("wait: {error}"))
            {
                assert!(status.success());
                let mut stdout = String::new();
                let mut pipe = child
                    .stdout
                    .take()
                    .unwrap_or_else(|| panic!("missing stdout"));
                std::io::Read::read_to_string(&mut pipe, &mut stdout)
                    .unwrap_or_else(|error| panic!("stdout: {error}"));
                assert!(stdout.contains("poisoned table rejected file stream"));
                break;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap_or_else(|error| panic!("kill: {error}"));
                child.wait().unwrap_or_else(|error| panic!("wait: {error}"));
                panic!("poisoned handle test timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn stale_epoch_and_closed_handle_never_reach_a_live_file() {
        let path = std::env::current_exe().unwrap_or_else(|error| panic!("executable: {error}"));
        let file = std::fs::File::open(path).unwrap_or_else(|error| panic!("open: {error}"));
        let (epoch, id) = insert(file).unwrap_or_else(|error| panic!("insert: {error:?}"));
        assert!(lookup(epoch ^ 1, id).is_err());
        assert!(lookup(epoch, id).is_ok());
        remove(epoch, id).unwrap_or_else(|error| panic!("close: {error:?}"));
        assert!(lookup(epoch, id).is_err());
    }
}
