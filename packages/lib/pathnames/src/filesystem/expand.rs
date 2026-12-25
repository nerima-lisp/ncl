//! The file system walk behind `DIRECTORY`.

use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

use super::wildcard_match;
use crate::components::{Components, component_matches, is_wild};

/// The directory segment that stands for any number of levels (`:WILD-INFERIORS`).
const INFERIORS: &str = "**";

struct Pattern {
    components: Vec<String>,
    /// The namestring ends in a separator, so only directories match it.
    directories_only: bool,
}

/// The existing files that `pattern`, a host namestring, describes, sorted and without repeats.
pub fn expand_pattern(pattern: &Path, matches: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut current = if pattern.is_absolute() {
        PathBuf::from(MAIN_SEPARATOR.to_string())
    } else {
        PathBuf::from(".")
    };
    // `components` drops a trailing separator, so read it from the text first.
    let directories_only = pattern.to_string_lossy().ends_with(MAIN_SEPARATOR);
    let components = pattern
        .components()
        .filter_map(|component| match component {
            Component::RootDir | Component::Prefix(_) => None,
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            Component::ParentDir => Some("..".to_owned()),
            Component::CurDir => Some(".".to_owned()),
        })
        .collect();
    let pattern = Pattern {
        components,
        directories_only,
    };
    pattern.expand(0, &mut current, matches)?;
    matches.sort();
    matches.dedup();
    Ok(())
}

impl Pattern {
    fn expand(
        &self,
        index: usize,
        current: &mut PathBuf,
        matches: &mut Vec<PathBuf>,
    ) -> std::io::Result<()> {
        let Some(component) = self.components.get(index) else {
            if current.exists() {
                matches.push(current.clone());
            }
            return Ok(());
        };
        let is_last = index + 1 == self.components.len();
        // A final `**` without a separator after it is a file name, not a directory level.
        if component == INFERIORS && (!is_last || self.directories_only) {
            return self.expand_inferiors(index, current, matches);
        }
        if is_wild(component) {
            let Some(entries) = entries_of(current)? else {
                return Ok(());
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let mut path = entry.path();
                if !is_last {
                    if wildcard_match(component, &name) && path.is_dir() {
                        self.expand(index + 1, &mut path, matches)?;
                    }
                } else if self.directories_only {
                    if wildcard_match(component, &name) && path.is_dir() {
                        matches.push(path);
                    }
                } else if file_matches(component, &name) {
                    matches.push(path);
                }
            }
            return Ok(());
        }
        current.push(component);
        if is_last {
            let found = if self.directories_only {
                current.is_dir()
            } else {
                current.exists()
            };
            if found {
                matches.push(current.clone());
            }
        } else if current.is_dir() {
            self.expand(index + 1, current, matches)?;
        }
        current.pop();
        Ok(())
    }

    /// Match the `**` at `index`: no level at `current`, then each directory below it.
    ///
    /// `**` continues only into real directories. A symbolic link to a directory counts as one
    /// level and the pattern goes on after `**` there, so a cycle of links cannot recurse: every
    /// call either moves to a later segment or goes one level down the real tree.
    fn expand_inferiors(
        &self,
        index: usize,
        current: &mut PathBuf,
        matches: &mut Vec<PathBuf>,
    ) -> std::io::Result<()> {
        self.expand(index + 1, current, matches)?;
        let Some(entries) = entries_of(current)? else {
            return Ok(());
        };
        for entry in entries {
            let entry = entry?;
            let mut path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let next = if entry.file_type()?.is_symlink() {
                index + 1
            } else {
                index
            };
            self.expand(next, &mut path, matches)?;
        }
        Ok(())
    }
}

/// The entries of `directory`, or `None` when it does not exist or may not be read.
///
/// An unreadable directory contributes no entries instead of failing the whole listing.
fn entries_of(directory: &Path) -> std::io::Result<Option<std::fs::ReadDir>> {
    match std::fs::read_dir(directory) {
        Ok(entries) => Ok(Some(entries)),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Match a file name as `PATHNAME-MATCH-P` does, name and type apart, when `pattern` has a type.
///
/// A pattern without a type is compared with the whole name, because a missing type in a
/// wildcard matches any type and `foo?` must not find `fooa.lisp`.
pub(super) fn file_matches(pattern: &str, name: &str) -> bool {
    let wildcard = Components::from_physical(pattern, None);
    if wildcard.kind.is_none() {
        return wildcard_match(pattern, name);
    }
    let file = Components::from_physical(name, None);
    component_matches(wildcard.name.as_deref(), file.name.as_deref())
        && component_matches(wildcard.kind.as_deref(), file.kind.as_deref())
}
