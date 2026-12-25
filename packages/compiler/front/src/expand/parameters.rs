//! Parsing lambda lists into the frozen [`LambdaList`] type.
//!
//! The parser enforces the section order of CLHS 3.4.1 (`&whole`,
//! `&environment`, required, `&optional`, `&rest` or `&body`, `&key`,
//! `&allow-other-keys`, `&aux`) and rejects a repeated keyword or name.

use ncl_object::{HeapRootedWord, HeapRootedWords, ObjectRef, Word, symbol_is_special};

use crate::error::FrontError;
use crate::expand::{FormExpander, LambdaListKind};
use crate::form::classify_form;
use crate::lambda_list::{AuxParam, KeyParam, LambdaList, OptionalParam, ParamName};
use crate::symbols::SymbolRef;

/// The section a parameter belongs to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Section {
    /// `&whole`.
    Whole,
    /// `&environment`.
    Environment,
    /// Required parameters.
    Required,
    /// `&optional`.
    Optional,
    /// `&rest`.
    Rest,
    /// `&body`.
    Body,
    /// `&key`.
    Key,
    /// `&allow-other-keys`, after which no parameter may appear.
    AllowOtherKeys,
    /// `&aux`.
    Aux,
}

impl Section {
    /// The position of the section keyword in the lambda list.
    const fn rank(self) -> u8 {
        match self {
            Self::Whole => 0,
            Self::Environment => 1,
            Self::Required => 2,
            Self::Optional => 3,
            Self::Rest | Self::Body => 4,
            Self::Key => 5,
            Self::AllowOtherKeys => 6,
            Self::Aux => 7,
        }
    }

    /// The section named by a lambda-list keyword.
    fn from_keyword(keyword: &str) -> Option<Self> {
        Some(match keyword {
            "&WHOLE" => Self::Whole,
            "&ENVIRONMENT" => Self::Environment,
            "&OPTIONAL" => Self::Optional,
            "&REST" => Self::Rest,
            "&BODY" => Self::Body,
            "&KEY" => Self::Key,
            "&ALLOW-OTHER-KEYS" => Self::AllowOtherKeys,
            "&AUX" => Self::Aux,
            _ => return None,
        })
    }
}

impl FormExpander<'_> {
    /// Parse a lambda list and bind its names in the innermost scope.
    ///
    /// Each name is bound as it is read, so a default form sees the parameters
    /// to its left and not its own (CLHS 3.4.1). The caller opens the scope.
    ///
    /// # Errors
    ///
    /// Returns [`FrontError::LambdaListOrder`] for a keyword out of order,
    /// [`FrontError::DuplicateLambdaListKeyword`] for a repeated keyword,
    /// [`FrontError::UnknownLambdaListKeyword`] for an unknown keyword or a
    /// macro-only keyword in an ordinary lambda list, and
    /// [`FrontError::DuplicateName`] for a repeated parameter name.
    pub fn expand_lambda_list(
        &mut self,
        form: Word,
        kind: LambdaListKind,
    ) -> Result<LambdaList, FrontError> {
        let elements = self.elements(form)?;
        let mut list = LambdaList::new();
        let mut section = Section::Required;
        let mut last_rank: Option<u8> = None;
        let mut seen: Vec<String> = Vec::new();
        let mut names: Vec<SymbolRef> = Vec::new();
        let mut index = 0;
        while let Some(element) = elements.get(index) {
            index += 1;
            let Some(keyword) = self.lambda_list_keyword(element.get())? else {
                self.push_parameter(&mut list, kind, section, element, &mut names)?;
                continue;
            };
            let keyword_symbol = SymbolRef::interned("COMMON-LISP", &keyword);
            let Some(next) = Section::from_keyword(&keyword) else {
                return Err(FrontError::UnknownLambdaListKeyword {
                    keyword: keyword_symbol,
                });
            };
            let macro_only = matches!(keyword.as_str(), "&WHOLE" | "&ENVIRONMENT" | "&BODY");
            if macro_only && kind != LambdaListKind::Macro {
                return Err(FrontError::UnknownLambdaListKeyword {
                    keyword: keyword_symbol,
                });
            }
            if seen.iter().any(|entry| entry == &keyword) {
                return Err(FrontError::DuplicateLambdaListKeyword {
                    keyword: keyword_symbol,
                });
            }
            if keyword == "&ALLOW-OTHER-KEYS" && last_rank != Some(Section::Key.rank()) {
                return Err(FrontError::LambdaListOrder {
                    keyword: keyword_symbol,
                });
            }
            if last_rank.is_some_and(|previous| next.rank() <= previous) {
                return Err(FrontError::LambdaListOrder {
                    keyword: keyword_symbol,
                });
            }
            seen.push(keyword.clone());
            last_rank = Some(next.rank());
            section = next;
            if next == Section::Key {
                list.key_section = true;
            }
            if next == Section::AllowOtherKeys {
                list.allow_other_keys = true;
            }
            if matches!(keyword.as_str(), "&WHOLE" | "&ENVIRONMENT") {
                let Some(argument) = elements.get(index) else {
                    return Err(FrontError::WrongNumberOfForms {
                        operator: keyword_symbol,
                        expected: "a variable after the lambda list keyword",
                        found: 0,
                    });
                };
                index += 1;
                let name = self.bind_parameter(argument.get())?;
                if keyword == "&WHOLE" {
                    list.whole = Some(name);
                } else {
                    list.environment = Some(name);
                }
            }
        }
        Ok(list)
    }

    /// Append one parameter to the current section.
    fn push_parameter(
        &mut self,
        list: &mut LambdaList,
        kind: LambdaListKind,
        section: Section,
        element: &HeapRootedWord,
        names: &mut Vec<SymbolRef>,
    ) -> Result<(), FrontError> {
        match section {
            Section::Whole | Section::Environment | Section::Required => {
                let name = self.parameter_name(kind, element.get())?;
                record_names(&name, names)?;
                list.required.push(name);
            }
            Section::Optional => {
                let parameter = self.optional_parameter(kind, element.get())?;
                record_names(&parameter.name, names)?;
                record_supplied(parameter.supplied_p.as_ref(), names)?;
                list.optional.push(parameter);
            }
            Section::Rest => {
                let name = self.parameter_name(kind, element.get())?;
                record_names(&name, names)?;
                list.rest = Some(name);
            }
            Section::Body => {
                let name = self.parameter_name(kind, element.get())?;
                record_names(&name, names)?;
                list.body = Some(name);
            }
            Section::Key => {
                let parameter = self.key_parameter(kind, element.get())?;
                record_names(&parameter.name, names)?;
                record_supplied(parameter.supplied_p.as_ref(), names)?;
                list.keys.push(parameter);
            }
            Section::AllowOtherKeys => {
                return Err(FrontError::LambdaListOrder {
                    keyword: SymbolRef::interned("COMMON-LISP", "&ALLOW-OTHER-KEYS"),
                });
            }
            Section::Aux => {
                let parameter = self.aux_parameter(kind, element.get())?;
                record_names(&parameter.name, names)?;
                list.aux.push(parameter);
            }
        }
        Ok(())
    }

    /// Read a lambda-list section keyword, if the word is one.
    fn lambda_list_keyword(&mut self, word: Word) -> Result<Option<String>, FrontError> {
        if !matches!(classify_form(self.ctx(), word), ObjectRef::Symbol(_)) {
            return Ok(None);
        }
        let name = self.symbol(word)?.name;
        Ok(name.starts_with('&').then_some(name))
    }

    /// Bind the symbol `word` as a parameter and return its name. A globally
    /// proclaimed special is also noted so the lambda declares it, as `let`
    /// does for its bindings.
    fn bind_parameter(&mut self, word: Word) -> Result<SymbolRef, FrontError> {
        let symbol = HeapRootedWord::new(self.ctx(), word)?;
        let is_special = symbol_is_special(self.ctx(), word).unwrap_or(false);
        let name = self.variable(word)?;
        self.bind_local_variable(&symbol, &name, is_special)?;
        if is_special {
            self.parameter_specials.push(name.clone());
        }
        Ok(name)
    }

    /// Parse and bind a parameter name or destructuring pattern.
    fn parameter_name(
        &mut self,
        kind: LambdaListKind,
        word: Word,
    ) -> Result<ParamName, FrontError> {
        if !word.is_cons() {
            return Ok(ParamName::Symbol(self.bind_parameter(word)?));
        }
        if kind != LambdaListKind::Macro {
            return Err(FrontError::UnknownLambdaListKeyword {
                keyword: SymbolRef::interned("COMMON-LISP", "&DESTRUCTURING"),
            });
        }
        let nested = self.expand_lambda_list(word, LambdaListKind::Macro)?;
        Ok(ParamName::Pattern(Box::new(nested)))
    }

    /// Parse an `&optional` parameter.
    fn optional_parameter(
        &mut self,
        kind: LambdaListKind,
        word: Word,
    ) -> Result<OptionalParam, FrontError> {
        let parts = self.parameter_parts(word)?;
        let default = parts
            .get(1)
            .map(|form| self.expand(form.get()))
            .transpose()?;
        let name = self.parameter_name(
            kind,
            parts
                .first()
                .ok_or_else(|| FrontError::MalformedDeclaration {
                    detail: "empty optional parameter specifier".to_owned(),
                })?
                .get(),
        )?;
        let supplied_p = parts
            .get(2)
            .map(|form| self.parameter_name(kind, form.get()))
            .transpose()?;
        Ok(OptionalParam {
            name,
            default,
            supplied_p,
        })
    }

    /// Parse an `&aux` parameter.
    fn aux_parameter(&mut self, kind: LambdaListKind, word: Word) -> Result<AuxParam, FrontError> {
        let parts = self.parameter_parts(word)?;
        let default = parts
            .get(1)
            .map(|form| self.expand(form.get()))
            .transpose()?;
        let name = self.parameter_name(
            kind,
            parts
                .first()
                .ok_or_else(|| FrontError::MalformedDeclaration {
                    detail: "empty aux parameter specifier".to_owned(),
                })?
                .get(),
        )?;
        Ok(AuxParam { name, default })
    }

    /// Parse a `&key` parameter.
    fn key_parameter(&mut self, kind: LambdaListKind, word: Word) -> Result<KeyParam, FrontError> {
        let parts = self.parameter_parts(word)?;
        let default = parts
            .get(1)
            .map(|form| self.expand(form.get()))
            .transpose()?;
        let (keyword, name) = self.key_names(
            kind,
            parts
                .first()
                .ok_or_else(|| FrontError::MalformedDeclaration {
                    detail: "empty key parameter specifier".to_owned(),
                })?
                .get(),
        )?;
        let supplied_p = parts
            .get(2)
            .map(|form| self.parameter_name(kind, form.get()))
            .transpose()?;
        Ok(KeyParam {
            keyword,
            name,
            default,
            supplied_p,
        })
    }

    /// Resolve the keyword and variable of a `&key` parameter.
    fn key_names(
        &mut self,
        kind: LambdaListKind,
        word: Word,
    ) -> Result<(SymbolRef, ParamName), FrontError> {
        if !word.is_cons() {
            let name = self.bind_parameter(word)?;
            return Ok((
                SymbolRef::keyword(name.name.clone()),
                ParamName::Symbol(name),
            ));
        }
        let parts = self.elements(word)?;
        let Some((keyword, rest)) = parts.split_first() else {
            return Err(FrontError::MalformedDeclaration {
                detail: "empty &key keyword specifier".to_owned(),
            });
        };
        let keyword = self.symbol(keyword.get())?;
        let Some(name) = rest.first() else {
            return Err(FrontError::MalformedDeclaration {
                detail: "&key keyword specifier has no variable".to_owned(),
            });
        };
        Ok((keyword, self.parameter_name(kind, name.get())?))
    }

    /// Split a parameter into its name and optional initializer parts.
    fn parameter_parts(&mut self, word: Word) -> Result<HeapRootedWords, FrontError> {
        if word.is_cons() {
            return self.elements(word);
        }
        Ok(HeapRootedWords::new(self.ctx(), &[word])?)
    }
}

/// Record the names bound by a parameter, rejecting duplicates.
fn record_names(name: &ParamName, names: &mut Vec<SymbolRef>) -> Result<(), FrontError> {
    match name {
        ParamName::Symbol(symbol) => {
            if names.iter().any(|existing| existing == symbol) {
                return Err(FrontError::DuplicateName {
                    name: symbol.clone(),
                });
            }
            names.push(symbol.clone());
        }
        ParamName::Pattern(pattern) => {
            for nested in &pattern.required {
                record_names(nested, names)?;
            }
        }
    }
    Ok(())
}

/// Record a supplied-p name, if present.
fn record_supplied(
    supplied: Option<&ParamName>,
    names: &mut Vec<SymbolRef>,
) -> Result<(), FrontError> {
    supplied.map_or(Ok(()), |supplied| record_names(supplied, names))
}
