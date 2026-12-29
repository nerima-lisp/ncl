//! Tests the file preservation contract of `OPEN`.

use ncl_runtime::Runtime;

#[test]
fn open_rename_preserves_the_existing_file() {
    let directory = std::env::temp_dir().join(format!("ncl-open-rename-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("original");
    let reserved = directory.join("original.ncl-backup-0");
    std::fs::write(&path, b"existing content").unwrap_or_else(|error| panic!("fixture: {error}"));
    std::fs::write(&reserved, b"other file").unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(let ((stream (open \"{}\" :direction :output :if-exists :rename))) (close stream))",
        path.display()
    );
    runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("open: {error}"));
    let files = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("read directory: {error}"))
        .map(|entry| {
            let entry = entry.unwrap_or_else(|error| panic!("directory entry: {error}"));
            (
                entry.path(),
                std::fs::read(entry.path()).unwrap_or_else(|error| panic!("read: {error}")),
            )
        })
        .collect::<Vec<_>>();
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert!(
        files
            .iter()
            .any(|(name, contents)| name != &path && contents == b"existing content")
    );
    assert!(
        files
            .iter()
            .any(|(name, contents)| name == &path && contents.is_empty())
    );
    assert!(
        files
            .iter()
            .any(|(name, contents)| name == &reserved && contents == b"other file")
    );
}

#[cfg(unix)]
#[test]
fn open_rename_preserves_existing_file_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let directory = std::env::temp_dir().join(format!("ncl-rename-mode-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("original");
    std::fs::write(&path, b"private").unwrap_or_else(|error| panic!("write: {error}"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .unwrap_or_else(|error| panic!("permissions: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(close (open \"{}\" :direction :output :if-exists :rename))",
        path.display()
    );
    runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("open: {error}"));
    let mode = std::fs::metadata(&path)
        .unwrap_or_else(|error| panic!("metadata: {error}"))
        .permissions()
        .mode()
        & 0o777;
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert_eq!(mode, 0o600);
}

#[cfg(unix)]
#[test]
fn open_output_creates_dangling_symlink_target() {
    use std::os::unix::fs::symlink;
    let directory = std::env::temp_dir().join(format!("ncl-dangling-link-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("link");
    let target = directory.join("target");
    symlink(&target, &path).unwrap_or_else(|error| panic!("symlink: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(let ((s (open \"{}\" :direction :output))) (write-char #\\x s) (close s))",
        path.display()
    );
    let result = runtime.eval(&source);
    let bytes = std::fs::read(&target);
    let link = std::fs::symlink_metadata(&path).map(|metadata| metadata.file_type().is_symlink());
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    result.unwrap_or_else(|error| panic!("open: {error}"));
    assert_eq!(
        bytes.unwrap_or_else(|error| panic!("target: {error}")),
        b"x"
    );
    assert!(link.unwrap_or_else(|error| panic!("link: {error}")));
}

#[cfg(unix)]
#[test]
fn open_rename_creates_dangling_symlink_target() {
    use std::os::unix::fs::symlink;
    let directory =
        std::env::temp_dir().join(format!("ncl-rename-dangling-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("link");
    let target = directory.join("target");
    symlink("target", &path).unwrap_or_else(|error| panic!("symlink: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(let ((s (open \"{}\" :direction :output :if-exists :rename))) (write-char #\\x s) (close s))",
        path.display()
    );
    let result = runtime.eval(&source);
    let bytes = std::fs::read(&target);
    let link = std::fs::symlink_metadata(&path).map(|metadata| metadata.file_type().is_symlink());
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    result.unwrap_or_else(|error| panic!("open: {error}"));
    assert_eq!(
        bytes.unwrap_or_else(|error| panic!("target: {error}")),
        b"x"
    );
    assert!(link.unwrap_or_else(|error| panic!("link: {error}")));
}
