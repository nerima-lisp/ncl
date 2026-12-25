use std::path::{Path, PathBuf};

use super::super::directory_builtin;
use super::super::expand::{expand_pattern, file_matches};
use super::{TestDirectory, runtime_and_context};
use crate::pathname::make_pathname_builtin;
use ncl_object::{BuiltinArgs, Local, MultipleValues, Scope, Word};

fn tree(directories: &[&str], files: &[&str]) -> Result<TestDirectory, std::io::Error> {
    let root = TestDirectory::new()?;
    for directory in directories {
        std::fs::create_dir(root.0.join(directory))?;
    }
    for file in files {
        std::fs::write(root.0.join(file), "")?;
    }
    Ok(root)
}

fn listed(root: &Path, pattern: &str) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut matches = Vec::new();
    expand_pattern(&root.join(pattern), &mut matches)?;
    Ok(matches)
}

fn under(root: &Path, names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(|name| root.join(name)).collect()
}

const ALL: [&str; 4] = [".foo", "Makefile", "a.lisp", "sub"];

#[test]
fn a_wild_name_and_type_also_match_entries_without_a_type() -> Result<(), std::io::Error> {
    let root = tree(&["sub"], &["Makefile", "a.lisp", ".foo"])?;

    assert_eq!(listed(&root.0, "*.*")?, under(&root.0, &ALL));
    assert_eq!(listed(&root.0, "*.lisp")?, under(&root.0, &["a.lisp"]));
    assert_eq!(listed(&root.0, "Make*.*")?, under(&root.0, &["Makefile"]));
    assert_eq!(listed(&root.0, "*")?, under(&root.0, &ALL));
    Ok(())
}

#[test]
fn a_pattern_with_a_type_compares_name_and_type_apart() {
    assert!(file_matches("*.*", ".foo"));
    assert!(file_matches("*.l*", "a.lisp"));
    assert!(!file_matches("*.l*", "a.lib.txt"));
    assert!(file_matches("foo?", "fooa"));
    assert!(!file_matches("foo?", "fooa.lisp"));
}

#[test]
fn a_wild_name_and_type_from_make_pathname_list_every_entry()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tree(&["sub"], &["Makefile", "a.lisp", ".foo"])?;
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let defaults_keyword = scope.intern(&runtime, "KEYWORD", "DEFAULTS")?;
    let name_keyword = scope.intern(&runtime, "KEYWORD", "NAME")?;
    let type_keyword = scope.intern(&runtime, "KEYWORD", "TYPE")?;
    let wild = scope.intern(&runtime, "KEYWORD", "WILD")?;
    let defaults = format!("{}{}", root.0.display(), std::path::MAIN_SEPARATOR);
    let defaults = scope.make_string(&runtime, &defaults.chars().collect::<Vec<_>>())?;
    let arguments = [
        scope.get(defaults_keyword).as_word(),
        scope.get(defaults).as_word(),
        scope.get(name_keyword).as_word(),
        scope.get(wild).as_word(),
        scope.get(type_keyword).as_word(),
        scope.get(wild).as_word(),
    ];
    let mut values = MultipleValues::new();
    let pattern = make_pathname_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&arguments),
        &mut values,
    )?;
    let pattern = scope.root::<Word>(Local::from_word(pattern));
    let arguments = [scope.get(pattern).as_word()];
    let matches = directory_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&arguments),
        &mut values,
    )?;
    let matches = scope.root::<Word>(Local::from_word(matches));
    let matches_word = scope.get(matches).as_word();
    let handles = scope.list_to_handle_vec(Local::from_word(matches_word))?;
    let actual = handles
        .iter()
        .map(|handle| {
            let word = scope.get(*handle).as_word();
            crate::pathname::path_from_word(scope.context_mut(), &runtime, word)
        })
        .collect::<Result<Vec<_>, _>>()?;

    assert_eq!(actual, under(&root.0, &ALL));
    Ok(())
}

#[test]
fn a_trailing_separator_matches_directories_only() -> Result<(), std::io::Error> {
    let root = tree(&["d1"], &["a.lisp", "d1/note.txt"])?;

    assert_eq!(listed(&root.0, "*/")?, under(&root.0, &["d1"]));
    assert_eq!(listed(&root.0, "d?/")?, under(&root.0, &["d1"]));
    assert_eq!(listed(&root.0, "d1/")?, under(&root.0, &["d1"]));
    assert!(listed(&root.0, "a.lisp/")?.is_empty());
    assert!(listed(&root.0, "d1/note.txt/")?.is_empty());
    assert!(listed(&root.0, "missing/**/")?.is_empty());
    Ok(())
}

#[test]
fn wild_inferiors_match_any_number_of_directory_levels() -> Result<(), std::io::Error> {
    let root = tree(
        &["d1", "d1/d2"],
        &["a.lisp", "d1/b.lisp", "d1/note.txt", "d1/d2/c.lisp"],
    )?;
    let lisp = under(&root.0, &["a.lisp", "d1/b.lisp", "d1/d2/c.lisp"]);

    assert_eq!(listed(&root.0, "**/*.lisp")?, lisp);
    assert_eq!(listed(&root.0, "**/**/*.lisp")?, lisp);
    assert_eq!(
        listed(&root.0, "**/")?,
        under(&root.0, &["", "d1", "d1/d2"])
    );
    assert_eq!(
        listed(&root.0, "**/d2/*.*")?,
        under(&root.0, &["d1/d2/c.lisp"])
    );
    assert_eq!(
        listed(&root.0, "**/*.*")?,
        under(
            &root.0,
            &[
                "a.lisp",
                "d1",
                "d1/b.lisp",
                "d1/d2",
                "d1/d2/c.lisp",
                "d1/note.txt"
            ]
        )
    );
    // With no separator after it, a final `**` is a file name and stays at one level.
    assert_eq!(listed(&root.0, "**")?, under(&root.0, &["a.lisp", "d1"]));
    Ok(())
}

#[cfg(unix)]
#[test]
fn wild_inferiors_do_not_continue_through_a_symbolic_link() -> Result<(), std::io::Error> {
    let root = tree(&["d1"], &["a.lisp", "d1/b.lisp"])?;
    std::os::unix::fs::symlink(&root.0, root.0.join("d1/loop"))?;

    assert_eq!(
        listed(&root.0, "**/*.lisp")?,
        under(&root.0, &["a.lisp", "d1/b.lisp", "d1/loop/a.lisp"])
    );
    assert_eq!(
        listed(&root.0, "**/")?,
        under(&root.0, &["", "d1", "d1/loop"])
    );
    Ok(())
}

/// The superuser may read a mode 000 directory, and then its files are listed too.
#[cfg(unix)]
#[test]
fn an_unreadable_directory_is_skipped() -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;

    let root = tree(
        &["d1", "d1/locked", "locked"],
        &["a.lisp", "d1/b.lisp", "d1/locked/c.lisp", "locked/d.lisp"],
    )?;
    let locked = [root.0.join("d1/locked"), root.0.join("locked")];
    let set_mode = |mode| {
        locked
            .each_ref()
            .map(|path| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)))
    };
    let locking = set_mode(0o000);
    let readable = std::fs::read_dir(&locked[0]).is_ok();
    let listings = ["locked/*.lisp", "**/*.lisp", "**/"].map(|pattern| listed(&root.0, pattern));
    for restored in set_mode(0o700) {
        restored?;
    }
    for result in locking {
        result?;
    }

    let [in_locked, lisp, directories] = listings;
    let (expected_in_locked, expected_lisp) = if readable {
        (
            under(&root.0, &["locked/d.lisp"]),
            under(
                &root.0,
                &["a.lisp", "d1/b.lisp", "d1/locked/c.lisp", "locked/d.lisp"],
            ),
        )
    } else {
        (Vec::new(), under(&root.0, &["a.lisp", "d1/b.lisp"]))
    };
    assert_eq!(in_locked?, expected_in_locked);
    assert_eq!(lisp?, expected_lisp);
    assert_eq!(
        directories?,
        under(&root.0, &["", "d1", "d1/locked", "locked"])
    );
    Ok(())
}
