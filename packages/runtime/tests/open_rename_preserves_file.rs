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
