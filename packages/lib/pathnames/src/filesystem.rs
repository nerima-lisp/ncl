use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, Scope, ThreadContext, Word, make_cons,
    with_root, with_rooted_slice,
};

use crate::components::Components;
use crate::designator::pathname_from_designator;
use crate::file_operations::{invalid_path, io_error};
use crate::keywords::keyword_arguments;
use crate::pathname::{
    common_case_to_local, current_directory, path_from_word, pathname_from_path, resolve_pathname,
    with_trailing_separator,
};
use crate::wild_operations::designator_components;

/// Resolve the designator of an operation that needs one file, so no wild pathname.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname, and `FILE-ERROR` for a wild
/// pathname or a logical one that no translation applies to.
pub fn resolve_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<PathBuf, ObjectError> {
    if designator_components(ctx, runtime, args.required(0)?)?.is_wild() {
        return Err(invalid_path(ctx, args.required(0)?));
    }
    resolve_pathname(ctx, runtime, args.required(0)?)
}

/// The host path of the file an opening operation names, and the pathname its stream keeps.
///
/// Later operations on the stream must name the same file whatever the defaults are, so a
/// designator is kept as it is only when it names an absolute path by itself.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname, and `FILE-ERROR` for a wild
/// pathname or a logical one that no translation applies to.
pub fn opened_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<(PathBuf, Word), ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    if path_from_word(ctx, runtime, args.required(0)?)?.is_absolute() {
        let pathname = pathname_from_designator(ctx, runtime, args.required(0)?)?;
        return Ok((path, pathname));
    }
    let path = current_directory()?.join(path);
    let pathname = pathname_from_path(ctx, runtime, &path)?;
    Ok((path, pathname))
}

/// The canonical path of an existing file, in directory syntax when it is a directory.
pub fn canonical_path(path: &Path) -> Result<PathBuf, std::io::Error> {
    std::fs::canonicalize(path).map(directory_syntax)
}

/// A directory with a trailing separator, and any other path as it is.
pub fn directory_syntax(path: PathBuf) -> PathBuf {
    if path.is_dir() {
        with_trailing_separator(path)
    } else {
        path
    }
}

pub fn probe_file_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    canonical_path(&path).map_or(Ok(Word::NIL), |truename| {
        pathname_from_path(ctx, runtime, &truename)
    })
}

pub fn truename_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    match canonical_path(&path) {
        Ok(truename) => pathname_from_path(ctx, runtime, &truename),
        Err(error) => Err(io_error(ctx, &error, args.required(0)?)),
    }
}

/// Whether a directory climbs above the root or out of `:WILD-INFERIORS`, which names no
/// directory (CLHS 19.2.2.4.3).
fn climbs_nowhere(components: &Components) -> bool {
    let climbs = |segment: Option<&String>| segment.is_some_and(|segment| segment == "..");
    let directory = &components.directory;
    (components.absolute && climbs(directory.first()))
        || directory
            .iter()
            .zip(directory.iter().skip(1))
            .any(|(segment, next)| segment == "**" && climbs(Some(next)))
}

pub fn directory_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    keyword_arguments(ctx, runtime, args, 1, [])?;
    if climbs_nowhere(&designator_components(ctx, runtime, args.required(0)?)?) {
        return Err(invalid_path(ctx, args.required(0)?));
    }
    let pattern = resolve_pathname(ctx, runtime, args.required(0)?)?;
    let mut matches = Vec::new();
    if let Err(error) = expand_pattern(&pattern, &mut matches) {
        return Err(io_error(ctx, &error, args.required(0)?));
    }
    matches.sort();
    with_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
        for path in matches.into_iter().rev() {
            let pathname = pathname_from_path(ctx, runtime, &directory_syntax(path))?;
            let mut pathname = pathname;
            with_root(ctx, &mut pathname, |ctx, pathname| {
                let Some(root) = roots.first_mut() else {
                    return Err(ObjectError::Layout);
                };
                *root = make_cons(ctx, runtime, pathname.get(), *root)?;
                Ok(())
            })?;
        }
        roots.first().copied().ok_or(ObjectError::Layout)
    })
}

pub fn directory_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    directory: &Path,
    common_case: bool,
) -> Result<Word, ObjectError> {
    let components = directory.components().collect::<Vec<_>>();
    build_directory_list(
        ctx,
        runtime,
        &components,
        directory.is_absolute(),
        common_case,
    )
}

fn build_directory_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    components: &[Component<'_>],
    absolute: bool,
    common_case: bool,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let mut list = scope.root::<Word>(ncl_object::Local::from_word(Word::NIL));
    for component in components.iter().rev() {
        let value = match component {
            Component::Normal(value) => {
                let value = value.to_string_lossy();
                if value == "*" {
                    scope.intern(runtime, "KEYWORD", "WILD")?
                } else if value == "**" {
                    scope.intern(runtime, "KEYWORD", "WILD-INFERIORS")?
                } else {
                    let value = common_case_to_local(value.into_owned(), common_case);
                    scope.make_string(runtime, &value.chars().collect::<Vec<_>>())?
                }
            }
            Component::ParentDir => scope.intern(runtime, "KEYWORD", "UP")?,
            Component::CurDir | Component::RootDir | Component::Prefix(_) => continue,
        };
        list = scope.make_cons(runtime, value, list)?;
    }
    let marker = if absolute { "ABSOLUTE" } else { "RELATIVE" };
    let marker = scope.intern(runtime, "KEYWORD", marker)?;
    list = scope.make_cons(runtime, marker, list)?;
    Ok(scope.get(list).as_word())
}

fn expand_pattern(pattern: &Path, matches: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut current = if pattern.is_absolute() {
        PathBuf::from(std::path::MAIN_SEPARATOR.to_string())
    } else {
        PathBuf::from(".")
    };
    let components = pattern
        .components()
        .filter_map(|component| match component {
            Component::RootDir | Component::Prefix(_) => None,
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            Component::ParentDir => Some("..".to_owned()),
            Component::CurDir => Some(".".to_owned()),
        })
        .collect::<Vec<_>>();
    expand_pattern_components(&components, 0, &mut current, matches)
}

fn expand_pattern_components(
    components: &[String],
    index: usize,
    current: &mut PathBuf,
    matches: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    let Some(component) = components.get(index) else {
        if current.exists() {
            matches.push(current.clone());
        }
        return Ok(());
    };
    let is_last = index + 1 == components.len();
    if component.contains('*') || component.contains('?') {
        let entries = match std::fs::read_dir(&*current) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            if !wildcard_match(component, &entry.file_name().to_string_lossy()) {
                continue;
            }
            let mut path = entry.path();
            if is_last {
                matches.push(path);
            } else if path.is_dir() {
                expand_pattern_components(components, index + 1, &mut path, matches)?;
            }
        }
        return Ok(());
    }
    current.push(component);
    if is_last {
        if current.exists() {
            matches.push(current.clone());
        }
        current.pop();
        return Ok(());
    }
    if current.is_dir() {
        expand_pattern_components(components, index + 1, current, matches)?;
    }
    current.pop();
    Ok(())
}

pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    let pattern = pattern.chars().collect::<Vec<_>>();
    let value = value.chars().collect::<Vec<_>>();
    let mut previous = vec![false; value.len() + 1];
    if let Some(first) = previous.first_mut() {
        *first = true;
    }
    for character in pattern {
        let mut current =
            vec![character == '*' && previous.first().is_some_and(|matched| *matched)];
        for (index, value_character) in value.iter().enumerate() {
            let diagonal = previous.get(index).is_some_and(|matched| *matched);
            let above = previous.get(index + 1).is_some_and(|matched| *matched);
            let left = current.last().is_some_and(|matched| *matched);
            current.push(match character {
                '*' => above || left,
                '?' => diagonal,
                literal => diagonal && literal == *value_character,
            });
        }
        previous = current;
    }
    previous.last().is_some_and(|matched| *matched)
}

pub fn delete_file_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(Word::TRUE),
        Err(error) => Err(io_error(ctx, &error, args.required(0)?)),
    }
}

/// Seconds from the start of universal time (1900) to the Unix epoch.
const UNIX_EPOCH_UNIVERSAL: i64 = 2_208_988_800;

fn universal_time(time: SystemTime) -> i64 {
    let seconds = |duration: Duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => UNIX_EPOCH_UNIVERSAL.saturating_add(seconds(after)),
        Err(before) => UNIX_EPOCH_UNIVERSAL.saturating_sub(seconds(before.duration())),
    }
}

pub fn file_write_date_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    match std::fs::metadata(path).and_then(|metadata| metadata.modified()) {
        Ok(modified) => Ok(Word::fixnum(universal_time(modified))),
        Err(error) => Err(io_error(ctx, &error, args.required(0)?)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{canonical_path, expand_pattern, probe_file_builtin, wildcard_match};
    use crate::accessors::pathname_directory_builtin;
    use crate::pathname::{make_pathname_builtin, pathname_from_path};
    use ncl_object::{
        BuiltinArgs, Local, MultipleValues, Package, Runtime, Scope, ThreadContext, Word, car, cdr,
        set_symbol_value,
    };

    #[cfg(test)]
    #[path = "builtins.rs"]
    mod builtins;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Result<Self, std::io::Error> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let index = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("ncl-pathnames-{}-{index}", std::process::id()));
                match std::fs::create_dir(&path) {
                    Ok(()) => return Ok(Self(path)),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _cleanup = std::fs::remove_dir_all(&self.0);
        }
    }

    fn runtime_and_context() -> (Runtime, ThreadContext) {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("thread: {error:?}"));
        ncl_clos::register(&runtime).unwrap_or_else(|error| panic!("CLOS: {error:?}"));
        crate::register(&mut ctx, &runtime).unwrap_or_else(|error| panic!("pathnames: {error:?}"));
        (runtime, ctx)
    }

    #[test]
    fn canonical_path_resolves_an_existing_path() -> Result<(), std::io::Error> {
        let path = std::env::current_dir()?;
        assert_eq!(canonical_path(&path)?, std::fs::canonicalize(path)?);
        Ok(())
    }

    #[test]
    fn wildcard_match_handles_stars_questions_and_unicode() {
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("prefix*suffix", "prefix-middle-suffix"));
        assert!(wildcard_match("file?.lisp", "file2.lisp"));
        assert!(!wildcard_match("file?.lisp", "file12.lisp"));
        assert!(wildcard_match("λ?.lisp", "λ語.lisp"));
        assert!(!wildcard_match("file.lisp", "files.lisp"));
    }

    #[test]
    fn make_pathname_wild_directory_is_an_absolute_wild_component() {
        let (runtime, mut ctx) = runtime_and_context();
        let mut scope = Scope::new(&mut ctx);
        let directory_keyword = scope
            .intern(&runtime, "KEYWORD", "DIRECTORY")
            .unwrap_or_else(|error| panic!("DIRECTORY keyword: {error:?}"));
        let wild_keyword = scope
            .intern(&runtime, "KEYWORD", "WILD")
            .unwrap_or_else(|error| panic!("WILD keyword: {error:?}"));
        let absolute_keyword = scope
            .intern(&runtime, "KEYWORD", "ABSOLUTE")
            .unwrap_or_else(|error| panic!("ABSOLUTE keyword: {error:?}"));
        let arguments = [
            scope.get(directory_keyword).as_word(),
            scope.get(wild_keyword).as_word(),
        ];
        let mut values = MultipleValues::new();

        let pathname = make_pathname_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut values,
        )
        .unwrap_or_else(|error| panic!("MAKE-PATHNAME: {error:?}"));
        let pathname = scope.root::<Word>(Local::from_word(pathname));
        let directory_args = [scope.get(pathname).as_word()];
        let directory = pathname_directory_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&directory_args),
            &mut values,
        )
        .unwrap_or_else(|error| panic!("PATHNAME-DIRECTORY: {error:?}"));
        let directory = scope.root::<Word>(Local::from_word(directory));
        let directory_word = scope.get(directory).as_word();
        let first = car(scope.context_mut(), directory_word)
            .unwrap_or_else(|error| panic!("absolute directory marker: {error:?}"));
        let tail = cdr(scope.context_mut(), directory_word)
            .unwrap_or_else(|error| panic!("wild directory tail: {error:?}"));
        let second = car(scope.context_mut(), tail)
            .unwrap_or_else(|error| panic!("wild directory component: {error:?}"));
        let rest = cdr(scope.context_mut(), tail)
            .unwrap_or_else(|error| panic!("directory list tail: {error:?}"));

        assert_eq!(first, scope.get(absolute_keyword).as_word());
        assert_eq!(second, scope.get(wild_keyword).as_word());
        assert_eq!(rest, Word::NIL);
    }

    #[test]
    fn expand_pattern_matches_nested_wildcards_and_ignores_missing_paths()
    -> Result<(), std::io::Error> {
        let directory = TestDirectory::new()?;
        let alpha = directory.0.join("alpha");
        let beta = directory.0.join("beta");
        std::fs::create_dir(&alpha)?;
        std::fs::create_dir(&beta)?;
        std::fs::write(alpha.join("file1.lisp"), "")?;
        std::fs::write(beta.join("file2.lisp"), "")?;
        std::fs::write(directory.0.join("not-a-directory"), "")?;

        let mut matches = Vec::new();
        expand_pattern(&directory.0.join("*").join("file?.lisp"), &mut matches)?;
        matches.sort();
        assert_eq!(matches, [alpha.join("file1.lisp"), beta.join("file2.lisp")]);

        let mut literal_match = Vec::new();
        expand_pattern(&alpha.join("file1.lisp"), &mut literal_match)?;
        assert_eq!(literal_match, [alpha.join("file1.lisp")]);

        let mut missing_matches = Vec::new();
        expand_pattern(
            &directory.0.join("missing-directory").join("file?.lisp"),
            &mut missing_matches,
        )?;
        assert!(missing_matches.is_empty());
        expand_pattern(
            &directory.0.join("*").join("missing?.lisp"),
            &mut missing_matches,
        )?;
        assert!(missing_matches.is_empty());
        Ok(())
    }

    #[test]
    fn probe_file_uses_parent_of_directory_defaults_without_separator() {
        let (runtime, mut ctx) = runtime_and_context();

        let directory =
            std::env::current_dir().unwrap_or_else(|error| panic!("current directory: {error}"));
        assert!(directory.is_dir());
        let basename = directory
            .file_name()
            .unwrap_or_else(|| panic!("current directory has no basename"))
            .to_string_lossy()
            .into_owned();
        let mut scope = Scope::new(&mut ctx);
        let defaults = pathname_from_path(scope.context_mut(), &runtime, &directory)
            .unwrap_or_else(|error| panic!("pathname defaults: {error:?}"));
        let defaults = scope.root::<Word>(Local::from_word(defaults));
        let common = runtime
            .find_package(scope.context_mut(), "COMMON-LISP")
            .unwrap_or_else(|| panic!("COMMON-LISP package is missing"));
        let (defaults_symbol, _) = Package::from_word(common)
            .intern(scope.context_mut(), &runtime, "*DEFAULT-PATHNAME-DEFAULTS*")
            .unwrap_or_else(|error| panic!("defaults symbol: {error:?}"));
        let defaults_word = scope.get(defaults).as_word();
        set_symbol_value(scope.context_mut(), defaults_symbol, defaults_word)
            .unwrap_or_else(|error| panic!("set defaults: {error:?}"));
        let relative_name = scope
            .make_string(&runtime, &basename.chars().collect::<Vec<_>>())
            .unwrap_or_else(|error| panic!("relative name: {error:?}"));
        let arguments = [scope.get(relative_name).as_word()];
        let mut values = MultipleValues::new();

        let result = probe_file_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut values,
        )
        .unwrap_or_else(|error| panic!("PROBE-FILE: {error:?}"));

        assert_ne!(result, Word::NIL);
    }
}
