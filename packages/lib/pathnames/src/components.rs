//! Pathname components, wildcard matching, and translation (CLHS 19.2 and 19.3).

use std::path::{Component, MAIN_SEPARATOR, Path};

use ncl_object::ObjectError;

use crate::filesystem::wildcard_match;
use crate::pathname::{path_name, path_type};

/// A pathname split into the parts that matching and translation compare.
///
/// `host` is `Some` exactly for logical pathnames. A `None` component is
/// unspecified, which a wildcard treats as matching anything.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Components {
    pub host: Option<String>,
    pub absolute: bool,
    pub directory: Vec<String>,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub version: Option<String>,
}

/// The segment that names the directory it appears in.
pub const HERE: &str = ".";

/// Whether a component holds a wildcard, using the same characters as `DIRECTORY`.
pub fn is_wild(component: &str) -> bool {
    component.contains('*') || component.contains('?')
}

fn specified(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn segments(text: &str, separator: char) -> Vec<String> {
    text.split(separator)
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Drop each `.`, which names the directory it appears in.
///
/// A relative directory made of nothing else keeps one, because `(:RELATIVE)` differs from a
/// directory that is not specified.
fn without_here(absolute: bool, mut directory: Vec<String>) -> Vec<String> {
    let here = directory.iter().any(|segment| segment == HERE);
    directory.retain(|segment| segment != HERE);
    if here && !absolute && directory.is_empty() {
        directory.push(HERE.to_owned());
    }
    directory
}

impl Components {
    pub fn from_physical(text: &str, version: Option<String>) -> Self {
        let (directory, file) = text.rsplit_once(MAIN_SEPARATOR).unwrap_or(("", text));
        let file = Path::new(file);
        let named = !file.as_os_str().is_empty();
        let absolute = text.starts_with(MAIN_SEPARATOR);
        Self {
            host: None,
            absolute,
            directory: without_here(absolute, segments(directory, MAIN_SEPARATOR)),
            name: named.then(|| path_name(file)).flatten(),
            kind: named.then(|| path_type(file)).flatten(),
            version,
        }
    }

    /// Read the last part as a type without a name, which the namestring alone cannot say.
    pub fn with_type_only(mut self) -> Self {
        let file = self.file_namestring();
        self.name = None;
        self.kind = Some(file.strip_prefix('.').unwrap_or(&file).to_owned());
        self
    }

    /// Whether the namestring ends in a type without a name.
    pub const fn is_type_only(&self) -> bool {
        self.name.is_none() && self.kind.is_some()
    }

    /// Split a logical namestring into its host and body.
    pub fn from_logical_namestring(text: &str) -> Result<Self, ObjectError> {
        let (host, body) = text.split_once(':').ok_or(ObjectError::Layout)?;
        Ok(Self::from_logical(host, body))
    }

    /// Fill the parts `self` leaves unspecified from `defaults` (CLHS `MERGE-PATHNAMES`).
    ///
    /// The host and the version follow rules of their own, so the caller settles both.
    pub fn merged_with(self, defaults: &Self) -> Self {
        let (absolute, directory) = if self.absolute {
            (true, self.directory)
        } else {
            let mut directory = defaults.directory.clone();
            directory.extend(self.directory);
            (
                defaults.absolute,
                without_here(defaults.absolute, directory),
            )
        };
        Self {
            host: self.host,
            absolute,
            directory,
            name: self.name.or_else(|| defaults.name.clone()),
            kind: self.kind.or_else(|| defaults.kind.clone()),
            version: self.version,
        }
    }

    /// Parse the body of a logical namestring that belongs to `host`.
    pub fn from_logical(host: &str, body: &str) -> Self {
        let body = body.to_ascii_uppercase();
        let relative = body.starts_with(';');
        let (directory, file) = body.rsplit_once(';').unwrap_or(("", body.as_str()));
        let mut fields = file.split('.');
        let name = fields.next().and_then(specified);
        let kind = fields.next().and_then(specified);
        let version = fields.next().and_then(specified);
        Self {
            host: Some(host.to_ascii_uppercase()),
            absolute: !relative,
            directory: segments(directory, ';'),
            name,
            kind,
            version,
        }
    }

    pub fn has_wild_directory(&self) -> bool {
        self.directory.iter().any(|segment| is_wild(segment))
    }

    pub fn has_wild_name(&self) -> bool {
        self.name.as_deref().is_some_and(is_wild)
    }

    pub fn has_wild_type(&self) -> bool {
        self.kind.as_deref().is_some_and(is_wild)
    }

    pub fn has_wild_version(&self) -> bool {
        self.version.as_deref().is_some_and(is_wild)
    }

    /// Whether these are the parts of a directory alone.
    pub const fn names_directory(&self) -> bool {
        !self.directory.is_empty() && self.name.is_none() && self.kind.is_none()
    }

    pub fn is_wild(&self) -> bool {
        self.has_wild_directory()
            || self.has_wild_name()
            || self.has_wild_type()
            || self.has_wild_version()
    }

    /// Lower the case of a logical pathname's parts for use on the host file system.
    pub fn to_physical_case(&self) -> Self {
        let lower = |text: &Option<String>| text.as_ref().map(|text| text.to_ascii_lowercase());
        Self {
            host: self.host.clone(),
            absolute: self.absolute,
            directory: self
                .directory
                .iter()
                .map(|segment| segment.to_ascii_lowercase())
                .collect(),
            name: lower(&self.name),
            kind: lower(&self.kind),
            version: self.version.clone(),
        }
    }

    fn file_namestring(&self) -> String {
        match (&self.name, &self.kind) {
            (Some(name), Some(kind)) => format!("{name}.{kind}"),
            (Some(name), None) => name.clone(),
            (None, Some(kind)) => format!(".{kind}"),
            (None, None) => String::new(),
        }
    }

    /// The directory part in host syntax, which is empty when none is specified.
    pub fn directory_namestring(&self) -> String {
        let mut text = String::new();
        if self.absolute {
            text.push(MAIN_SEPARATOR);
        }
        for segment in &self.directory {
            text.push_str(segment);
            text.push(MAIN_SEPARATOR);
        }
        text
    }

    /// Whether `path` is absolute, and its segments.
    pub fn directory_of(path: &Path) -> (bool, Vec<String>) {
        let segments = path
            .components()
            .filter(|component| matches!(component, Component::Normal(_) | Component::ParentDir))
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect();
        (path.is_absolute(), segments)
    }

    pub fn physical_namestring(&self) -> String {
        self.directory_namestring() + &self.file_namestring()
    }

    pub fn logical_namestring(&self, host: &str) -> String {
        let mut text = format!("{host}:");
        if !self.absolute {
            text.push(';');
        }
        for segment in self.directory.iter().filter(|segment| *segment != HERE) {
            text.push_str(segment);
            text.push(';');
        }
        text.push_str(&self.file_namestring());
        if let (Some(_), Some(_), Some(version)) = (&self.name, &self.kind, &self.version) {
            text.push('.');
            text.push_str(version);
        }
        text
    }
}

/// The text each `*` in `pattern` stands for when it matches `value`.
fn star_captures(pattern: &str, value: &str) -> Option<Vec<String>> {
    let mut characters = pattern.chars();
    let Some(first) = characters.next() else {
        return value.is_empty().then(Vec::new);
    };
    let rest = characters.as_str();
    if first == '*' {
        let mut boundaries = value
            .char_indices()
            .map(|(index, _)| index)
            .chain([value.len()]);
        return boundaries.find_map(|boundary| {
            let (head, tail) = value.split_at(boundary);
            star_captures(rest, tail).map(|mut captures| {
                captures.insert(0, head.to_owned());
                captures
            })
        });
    }
    let mut values = value.chars();
    let candidate = values.next()?;
    if first != '?' && first != candidate {
        return None;
    }
    star_captures(rest, values.as_str())
}

/// What each wildcard of a directory pattern stands for.
#[derive(Clone, Debug, Default)]
struct DirectoryCaptures {
    inferiors: Vec<Vec<String>>,
    singles: Vec<String>,
}

/// Match directory segments. Each recursive call drops one pattern segment.
fn match_directory(pattern: &[String], value: &[String], captures: &mut DirectoryCaptures) -> bool {
    let Some((segment, rest)) = pattern.split_first() else {
        return value.is_empty();
    };
    if segment == "**" {
        return (0..=value.len()).any(|length| {
            let (head, tail) = value.split_at(length);
            let mut attempt = captures.clone();
            attempt.inferiors.push(head.to_vec());
            let matched = match_directory(rest, tail, &mut attempt);
            if matched {
                *captures = attempt;
            }
            matched
        });
    }
    let Some((candidate, tail)) = value.split_first() else {
        return false;
    };
    if !wildcard_match(segment, candidate) {
        return false;
    }
    if is_wild(segment) {
        captures.singles.push(candidate.clone());
    }
    match_directory(rest, tail, captures)
}

/// Whether a name or type `value` fits `pattern`; an unspecified pattern fits anything.
pub fn component_matches(pattern: Option<&str>, value: Option<&str>) -> bool {
    pattern.is_none_or(|pattern| {
        pattern == "*" || value.is_some_and(|value| wildcard_match(pattern, value))
    })
}

fn directory_captures(source: &Components, wildcard: &Components) -> Option<DirectoryCaptures> {
    let mut captures = DirectoryCaptures::default();
    if wildcard.directory.is_empty() && !wildcard.absolute {
        captures.inferiors.push(source.directory.clone());
        return Some(captures);
    }
    (wildcard.absolute == source.absolute
        && match_directory(&wildcard.directory, &source.directory, &mut captures))
    .then_some(captures)
}

/// Whether `source` is one of the pathnames `wildcard` describes.
pub fn matches(source: &Components, wildcard: &Components) -> bool {
    let version = match (wildcard.version.as_deref(), source.version.as_deref()) {
        (None | Some("*"), _) | (Some("NEWEST"), None) => true,
        (Some(expected), actual) => actual == Some(expected),
    };
    version
        && (wildcard.host.is_none() || wildcard.host == source.host)
        && component_matches(wildcard.name.as_deref(), source.name.as_deref())
        && component_matches(wildcard.kind.as_deref(), source.kind.as_deref())
        && directory_captures(source, wildcard).is_some()
}

fn translate_component(
    source: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
) -> Option<String> {
    let Some(to) = to.filter(|to| *to != "*") else {
        return source.map(str::to_owned);
    };
    if !to.contains('*') {
        return Some(to.to_owned());
    }
    let captures = match (from, source) {
        (Some(from), Some(source)) if from != "*" => star_captures(from, source),
        (_, source) => source.map(|source| vec![source.to_owned()]),
    };
    let mut captures = captures.unwrap_or_default().into_iter();
    let mut pieces = to.split('*');
    let mut result = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        result.push_str(&captures.next().unwrap_or_default());
        result.push_str(piece);
    }
    Some(result)
}

/// Translate `source`, which must match `from`, into the shape of `to`.
pub fn translate(source: &Components, from: &Components, to: &Components) -> Option<Components> {
    let into_physical = source.host.is_some() && to.host.is_none();
    let (source, from) = if into_physical {
        (source.to_physical_case(), from.to_physical_case())
    } else {
        (source.clone(), from.clone())
    };
    if !matches(&source, &from) {
        return None;
    }
    let captures = directory_captures(&source, &from)?;
    let (absolute, directory) = if to.directory.is_empty() && !to.absolute {
        (source.absolute, source.directory.clone())
    } else {
        let mut inferiors = captures.inferiors.into_iter();
        let mut singles = captures.singles.into_iter();
        let mut directory = Vec::new();
        for segment in &to.directory {
            if segment == "**" {
                directory.extend(inferiors.next().unwrap_or_default());
            } else if segment == "*" {
                let capture = singles.next();
                directory.push(capture.as_ref().unwrap_or(segment).clone());
            } else {
                directory.push(segment.clone());
            }
        }
        (to.absolute, directory)
    };
    Some(Components {
        host: to.host.clone(),
        absolute,
        directory,
        name: translate_component(
            source.name.as_deref(),
            from.name.as_deref(),
            to.name.as_deref(),
        ),
        kind: translate_component(
            source.kind.as_deref(),
            from.kind.as_deref(),
            to.kind.as_deref(),
        ),
        version: translate_component(
            source.version.as_deref(),
            from.version.as_deref(),
            to.version.as_deref(),
        ),
    })
}

#[cfg(test)]
#[path = "tests_components.rs"]
mod tests;
