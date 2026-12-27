use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::super::{
    Runtime, delete_directory_tree_builtin, delete_file_builtin, directory_builtin, expand_pattern,
    file_write_date_builtin, truename_builtin,
};
use super::{TestDirectory, runtime_and_context};
use crate::accessors::pathname_directory_builtin;
use ncl_object::{
    BuiltinArgs, Local, MultipleValues, ObjectRef, Scope, ThreadContext, Word, classify_object,
    string_length, string_ref, symbol_name,
};

fn rust_string(ctx: &ThreadContext, word: Word) -> String {
    let length =
        string_length(ctx, word).unwrap_or_else(|error| panic!("string length: {error:?}"));
    (0..length)
        .map(|index| {
            string_ref(ctx, word, index)
                .unwrap_or_else(|error| panic!("string character: {error:?}"))
        })
        .collect()
}

fn create_files() -> (TestDirectory, PathBuf, PathBuf) {
    let directory =
        TestDirectory::new().unwrap_or_else(|error| panic!("temporary directory: {error}"));
    let alpha = directory.0.join("alpha");
    let beta = directory.0.join("beta");
    std::fs::create_dir(&alpha).unwrap_or_else(|error| panic!("alpha directory: {error}"));
    std::fs::create_dir(&beta).unwrap_or_else(|error| panic!("beta directory: {error}"));
    let first_file = alpha.join("file1.lisp");
    let second_file = beta.join("file2.lisp");
    std::fs::write(&first_file, "first").unwrap_or_else(|error| panic!("first file: {error}"));
    std::fs::write(&second_file, "second").unwrap_or_else(|error| panic!("second file: {error}"));
    (directory, first_file, second_file)
}

#[test]
fn directory_returns_sorted_matches_for_nested_wildcards() {
    let (directory, first_file, second_file) = create_files();
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pattern = directory.0.join("*").join("file?.lisp");
    let pattern = scope
        .make_string(
            &runtime,
            &pattern.to_string_lossy().chars().collect::<Vec<_>>(),
        )
        .unwrap_or_else(|error| panic!("directory pattern: {error:?}"));
    let pattern_args = [scope.get(pattern).as_word()];
    let mut values = MultipleValues::new();
    let matches = directory_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&pattern_args),
        &mut values,
    )
    .unwrap_or_else(|error| panic!("DIRECTORY: {error:?}"));
    let matches = scope.root::<Word>(Local::from_word(matches));
    let matches_word = scope.get(matches).as_word();
    let match_handles = scope
        .list_to_handle_vec(Local::from_word(matches_word))
        .unwrap_or_else(|error| panic!("DIRECTORY result list: {error:?}"));
    let actual_paths = match_handles
        .iter()
        .map(|handle| {
            let word = scope.get(*handle).as_word();
            crate::pathname::path_from_word(scope.context_mut(), &runtime, word)
        })
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|error| panic!("DIRECTORY pathname: {error:?}"));
    assert_eq!(actual_paths, [first_file, second_file]);
}

#[test]
fn directory_rejects_parent_after_wild_inferiors() -> Result<(), Box<dyn std::error::Error>> {
    let root = TestDirectory::new()?;
    let keep = root.0.join("keep");
    std::fs::write(&keep, "contents")?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pattern = root.0.join("**").join("..").join("*");
    let pattern = scope.make_string(
        &runtime,
        &pattern.to_string_lossy().chars().collect::<Vec<_>>(),
    )?;
    let args = [scope.get(pattern).as_word()];
    let result = directory_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&args),
        &mut MultipleValues::new(),
    );
    assert_file_error(scope.context_mut(), result);
    assert_eq!(std::fs::read_to_string(keep)?, "contents");
    Ok(())
}

#[cfg(unix)]
#[test]
fn directory_reports_exhausted_file_descriptors() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::process::Command::new("sh")
        .args(["-c", "ulimit -n 64 2>/dev/null || true; exec \"$@\"", "_"])
        .arg(std::env::current_exe()?)
        .args([
            "--exact",
            "filesystem::tests::builtins::directory_fd_exhaustion_child",
            "--ignored",
            "--nocapture",
        ])
        .env("NCL_PATHNAMES_FD_CHILD", "1")
        .output()?;
    assert!(
        output.status.success(),
        "child failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    Ok(())
}

#[cfg(unix)]
#[test]
#[ignore = "runs in an isolated child process"]
fn directory_fd_exhaustion_child() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("NCL_PATHNAMES_FD_CHILD").is_none() {
        return directory_reports_exhausted_file_descriptors();
    }
    let root = TestDirectory::new()?;
    let keep = root.0.join("keep");
    std::fs::write(&keep, "contents")?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pattern = root.0.join("*");
    let pattern = scope.make_string(
        &runtime,
        &pattern.to_string_lossy().chars().collect::<Vec<_>>(),
    )?;
    let args = [scope.get(pattern).as_word()];
    let mut files = Vec::new();
    for _ in 0..256 {
        match std::fs::File::open("/dev/null") {
            Ok(file) => files.push(file),
            Err(_) => break,
        }
    }
    let error = std::fs::read_dir(&root.0)
        .err()
        .ok_or("file descriptors were not exhausted")?;
    assert!(!matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
    ));
    let result = directory_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&args),
        &mut MultipleValues::new(),
    );
    drop(files);
    assert_file_error(scope.context_mut(), result);
    assert_eq!(std::fs::read_to_string(keep)?, "contents");
    Ok(())
}

#[test]
fn pathname_directory_returns_absolute_mode_and_parent_components() {
    let (_directory, first_file, _second_file) = create_files();
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let mut values = MultipleValues::new();
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &first_file)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let pathname_args = [scope.get(pathname).as_word()];
    let components = pathname_directory_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&pathname_args),
        &mut values,
    )
    .unwrap_or_else(|error| panic!("PATHNAME-DIRECTORY: {error:?}"));
    let components = scope.root::<Word>(Local::from_word(components));
    let components_word = scope.get(components).as_word();
    let component_handles = scope
        .list_to_handle_vec(Local::from_word(components_word))
        .unwrap_or_else(|error| panic!("pathname directory list: {error:?}"));
    let actual_components = component_handles
        .as_slice()
        .iter()
        .map(|handle| {
            let value = scope.get(*handle).as_word();
            let name = match classify_object(scope.context(), value) {
                ObjectRef::Symbol(_) => symbol_name(scope.context(), value)
                    .unwrap_or_else(|error| panic!("directory mode name: {error:?}")),
                _ => value,
            };
            rust_string(scope.context(), name)
        })
        .collect::<Vec<_>>();
    let expected_components = first_file
        .parent()
        .unwrap_or_else(|| panic!("file has no parent directory"))
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual_components,
        std::iter::once("ABSOLUTE".to_owned())
            .chain(expected_components)
            .collect::<Vec<_>>()
    );
}

#[test]
fn truename_returns_the_canonical_existing_path() {
    let (_directory, first_file, _second_file) = create_files();
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let mut values = MultipleValues::new();
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &first_file)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let file_args = [scope.get(pathname).as_word()];
    let truename = truename_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&file_args),
        &mut values,
    )
    .unwrap_or_else(|error| panic!("TRUENAME: {error:?}"));
    assert_eq!(
        crate::pathname::path_from_word(scope.context_mut(), &runtime, truename)
            .unwrap_or_else(|error| panic!("truename pathname: {error:?}")),
        std::fs::canonicalize(first_file)
            .unwrap_or_else(|error| panic!("canonical first file: {error}"))
    );
}

#[test]
fn file_write_date_returns_the_file_time_in_universal_time() {
    let (_directory, first_file, _second_file) = create_files();
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let mut values = MultipleValues::new();
    let modified = std::fs::metadata(&first_file)
        .unwrap_or_else(|error| panic!("file metadata: {error}"))
        .modified()
        .unwrap_or_else(|error| panic!("modified time: {error}"));
    let unix_seconds = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_else(|error| panic!("modified before Unix epoch: {error}"))
        .as_secs();
    let expected = i64::try_from(unix_seconds)
        .unwrap_or_else(|error| panic!("modified timestamp out of range: {error}"))
        + 2_208_988_800;
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &first_file)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let file_args = [scope.get(pathname).as_word()];
    let write_date = file_write_date_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&file_args),
        &mut values,
    )
    .unwrap_or_else(|error| panic!("FILE-WRITE-DATE: {error:?}"));
    assert_eq!(write_date.as_fixnum(), Some(expected));
}

#[test]
fn file_write_date_counts_back_from_the_unix_epoch() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, first_file, _second_file) = create_files();
    let modified = UNIX_EPOCH
        .checked_sub(Duration::from_secs(10))
        .ok_or("no time before the Unix epoch")?;
    std::fs::File::options()
        .write(true)
        .open(&first_file)?
        .set_modified(modified)?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &first_file)?;
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let file_args = [scope.get(pathname).as_word()];
    let write_date = file_write_date_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&file_args),
        &mut MultipleValues::new(),
    )?;
    assert_eq!(write_date.as_fixnum(), Some(2_208_988_790));
    Ok(())
}

#[test]
fn a_leading_dot_names_the_current_directory() -> Result<(), std::io::Error> {
    let mut matches = Vec::new();
    expand_pattern(Path::new("./Cargo.tom?"), &mut matches)?;
    assert_eq!(matches, [PathBuf::from("./Cargo.toml")]);
    Ok(())
}

#[test]
fn delete_file_removes_the_path_and_file_write_date_rejects_it() {
    let (_directory, first_file, _second_file) = create_files();
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let mut values = MultipleValues::new();
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &first_file)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let file_args = [scope.get(pathname).as_word()];
    assert_eq!(
        delete_file_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&file_args),
            &mut values,
        ),
        Ok(Word::TRUE)
    );
    assert!(!first_file.exists());
    assert_eq!(
        file_write_date_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&file_args),
            &mut values,
        ),
        Err(ncl_object::ObjectError::TypeError)
    );
}

fn call_delete_tree(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    path: &Path,
    ignore_missing: bool,
) -> Result<Word, ncl_object::ObjectError> {
    let mut scope = Scope::new(ctx);
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), runtime, path)?;
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let args = [
        scope.get(pathname).as_word(),
        if ignore_missing {
            Word::TRUE
        } else {
            Word::NIL
        },
    ];
    delete_directory_tree_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&args),
        &mut MultipleValues::new(),
    )
}

fn assert_file_error(ctx: &mut ThreadContext, result: Result<Word, ncl_object::ObjectError>) {
    assert_eq!(result, Err(ncl_object::ObjectError::TypeError));
    assert!(matches!(
        ctx.take_pending_lisp_error(),
        Some(ncl_object::LispError::Condition(
            ncl_object::typed::ConditionErrorData::FileError { .. }
        ))
    ));
}

#[test]
fn delete_tree_rejects_missing_policy_without_deleting() -> Result<(), std::io::Error> {
    let root = TestDirectory::new()?;
    let tree = root.0.join("tree");
    std::fs::create_dir(&tree)?;
    let keep = tree.join("keep");
    std::fs::write(&keep, "contents")?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &tree)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let args = [scope.get(pathname).as_word()];
    assert_eq!(
        delete_directory_tree_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&args),
            &mut MultipleValues::new(),
        ),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert!(tree.is_dir());
    assert_eq!(std::fs::read_to_string(keep)?, "contents");
    Ok(())
}

#[test]
fn delete_tree_rejects_non_boolean_policy() -> Result<(), std::io::Error> {
    let root = TestDirectory::new()?;
    let tree = root.0.join("tree");
    std::fs::create_dir(&tree)?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let pathname = crate::pathname::pathname_from_path(scope.context_mut(), &runtime, &tree)
        .unwrap_or_else(|error| panic!("pathname: {error:?}"));
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let args = [scope.get(pathname).as_word(), Word::fixnum(0)];
    assert_eq!(
        delete_directory_tree_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&args),
            &mut MultipleValues::new(),
        ),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert!(tree.is_dir());
    Ok(())
}

#[test]
fn delete_tree_rejects_wild_pathnames() -> Result<(), std::io::Error> {
    let root = TestDirectory::new()?;
    let tree = root.0.join("tree");
    std::fs::create_dir(&tree)?;
    std::fs::write(tree.join("keep"), "keep")?;
    let (runtime, mut ctx) = runtime_and_context();
    let result = call_delete_tree(&runtime, &mut ctx, &root.0.join("*"), true);
    assert_file_error(&mut ctx, result);
    assert_eq!(std::fs::read_to_string(tree.join("keep"))?, "keep");
    Ok(())
}

#[cfg(unix)]
#[test]
fn delete_tree_preserves_symlink_targets_and_reports_errors() -> Result<(), std::io::Error> {
    let root = TestDirectory::new()?;
    let outside = TestDirectory::new()?;
    let keep = outside.0.join("keep");
    std::fs::write(&keep, "keep")?;
    let parent = root.0.join("parent");
    std::fs::create_dir(&parent)?;
    let ancestor = root.0.join("ancestor");
    std::os::unix::fs::symlink(&parent, &ancestor)?;
    let tree = ancestor.join("tree");
    std::fs::create_dir(&tree)?;
    std::fs::write(tree.join("a*b?c"), "inside")?;
    std::os::unix::fs::symlink(&outside.0, tree.join("child-link"))?;
    let (runtime, mut ctx) = runtime_and_context();
    assert_eq!(
        call_delete_tree(&runtime, &mut ctx, &tree, false),
        Ok(Word::TRUE)
    );
    assert!(!parent.join("tree").exists());
    assert_eq!(std::fs::read_to_string(&keep)?, "keep");

    for slash in [false, true] {
        let link = root.0.join("root-link");
        std::os::unix::fs::symlink(&outside.0, &link)?;
        let path = if slash { link.join("") } else { link.clone() };
        assert_eq!(
            call_delete_tree(&runtime, &mut ctx, &path, false),
            Ok(Word::TRUE)
        );
        assert!(std::fs::symlink_metadata(&link).is_err());
        assert_eq!(std::fs::read_to_string(&keep)?, "keep");
    }

    let file = root.0.join("file");
    std::fs::write(&file, "file")?;
    for path in [file.clone(), root.0.join("missing")] {
        let result = call_delete_tree(&runtime, &mut ctx, &path, false);
        assert_file_error(&mut ctx, result);
        assert_eq!(std::fs::read_to_string(&keep)?, "keep");
    }
    assert_eq!(
        call_delete_tree(&runtime, &mut ctx, &root.0.join("missing"), true),
        Ok(Word::NIL)
    );
    let result = call_delete_tree(&runtime, &mut ctx, &file, true);
    assert_file_error(&mut ctx, result);
    let broken = root.0.join("broken");
    std::os::unix::fs::symlink(root.0.join("missing-target"), &broken)?;
    assert_eq!(
        call_delete_tree(&runtime, &mut ctx, &broken, true),
        Ok(Word::TRUE)
    );
    assert!(std::fs::symlink_metadata(&broken).is_err());
    assert_eq!(std::fs::read_to_string(&keep)?, "keep");
    assert_eq!(std::fs::read_to_string(file)?, "file");
    Ok(())
}

#[cfg(unix)]
#[test]
fn delete_tree_does_not_ignore_permission_errors() -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;

    let root = TestDirectory::new()?;
    let locked = root.0.join("locked");
    std::fs::create_dir(&locked)?;
    let broken = locked.join("broken");
    let probe = locked.join("probe");
    std::os::unix::fs::symlink(root.0.join("missing"), &broken)?;
    std::os::unix::fs::symlink(root.0.join("missing"), &probe)?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555))?;
    let denied = match std::fs::remove_file(&probe) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => true,
        Ok(()) => false,
        Err(error) => {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))?;
            return Err(error);
        }
    };
    let (runtime, mut ctx) = runtime_and_context();
    let result = denied.then(|| call_delete_tree(&runtime, &mut ctx, &broken, true));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))?;
    if let Some(result) = result {
        assert_file_error(&mut ctx, result);
        assert!(std::fs::symlink_metadata(&broken)?.file_type().is_symlink());
    }
    Ok(())
}
