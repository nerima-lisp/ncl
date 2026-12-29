//! Tests `OPEN` when the operating system denies access to a path.

#[cfg(unix)]
#[test]
fn missing_policy_does_not_hide_permission_errors() {
    use ncl_runtime::Runtime;
    use std::os::unix::fs::PermissionsExt;

    let directory =
        std::env::temp_dir().join(format!("ncl-open-permission-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("file");
    std::fs::write(&path, b"content").unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o000))
        .unwrap_or_else(|error| panic!("permissions: {error}"));
    let metadata = std::fs::metadata(&path);
    let source = format!(
        "(handler-case (progn (open \"{}\" :if-does-not-exist nil) 0) (file-error () 1))",
        path.display()
    );
    let result = runtime.eval(&source);
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
        .unwrap_or_else(|error| panic!("restore permissions: {error}"));
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert!(matches!(metadata, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied));
    assert_eq!(
        result
            .unwrap_or_else(|error| panic!("open: {error}"))
            .as_fixnum(),
        Some(1)
    );
}
