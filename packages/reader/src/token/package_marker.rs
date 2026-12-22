//! Package marker splitting for a raw token.

use super::TokenChar;
use crate::error::ReadError;

/// The kind of package marker in a token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Marker {
    None,
    Keyword,
    Named,
    PackageObject,
}

/// The package and name ranges produced by [`Token::split`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TokenParts {
    marker: Marker,
    package: std::ops::Range<usize>,
    name: std::ops::Range<usize>,
}

impl TokenParts {
    #[must_use]
    pub(super) const fn marker(&self) -> Marker {
        self.marker
    }

    #[must_use]
    pub(super) const fn package(&self) -> &std::ops::Range<usize> {
        &self.package
    }

    #[must_use]
    pub(super) const fn name(&self) -> &std::ops::Range<usize> {
        &self.name
    }
}

/// Split a raw token on its unescaped colon package marker.
pub(super) fn split_marker(
    chars: &[TokenChar],
    ends_with_empty_multiple_escape: bool,
) -> Result<TokenParts, ReadError> {
    let colons: Vec<usize> = chars
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.is_escaped() && c.character() == ':')
        .map(|(i, _)| i)
        .collect();
    let token: String = chars.iter().map(|c| c.character()).collect();
    let length = chars.len();
    match colons.as_slice() {
        [] => Ok(TokenParts {
            marker: Marker::None,
            package: 0..0,
            name: 0..length,
        }),
        [p] => {
            if *p == 0 {
                if length == 1 && !ends_with_empty_multiple_escape {
                    return Err(ReadError::InvalidSymbolToken(token));
                }
                Ok(TokenParts {
                    marker: Marker::Keyword,
                    package: 0..0,
                    name: 1..length,
                })
            } else if *p == length - 1 {
                if ends_with_empty_multiple_escape {
                    Ok(TokenParts {
                        marker: Marker::Named,
                        package: 0..*p,
                        name: length..length,
                    })
                } else {
                    Ok(TokenParts {
                        marker: Marker::PackageObject,
                        package: 0..*p,
                        name: *p..*p,
                    })
                }
            } else {
                Ok(TokenParts {
                    marker: Marker::Named,
                    package: 0..*p,
                    name: *p + 1..length,
                })
            }
        }
        [p1, p2] => {
            if *p2 != *p1 + 1 || *p1 == 0 {
                return Err(ReadError::InvalidSymbolToken(token));
            }
            if *p2 == length - 1 {
                if ends_with_empty_multiple_escape {
                    Ok(TokenParts {
                        marker: Marker::Named,
                        package: 0..*p1,
                        name: length..length,
                    })
                } else {
                    Ok(TokenParts {
                        marker: Marker::PackageObject,
                        package: 0..*p1,
                        name: *p1..*p1,
                    })
                }
            } else {
                Ok(TokenParts {
                    marker: Marker::Named,
                    package: 0..*p1,
                    name: *p2 + 1..length,
                })
            }
        }
        [_, _, _, ..] => Err(ReadError::InvalidSymbolToken(token)),
    }
}
