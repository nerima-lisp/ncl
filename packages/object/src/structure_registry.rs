use crate::{ObjectError, ThreadContext, Word};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct StructureRegistry {
    pub by_layout: HashMap<u32, StructureDescription>,
    pub by_symbol: HashMap<StructureSymbol, u32>,
}

#[derive(Debug)]
pub struct StructureDescription {
    pub layout: crate::StructureLayout,
    pub parent: Option<crate::StructureLayout>,
}

/// The package part of an uninterned symbol's registry key.
const UNINTERNED_PACKAGE: &str = "\u{1}UNINTERNED";

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct StructureSymbol {
    package: String,
    pub name: String,
}

impl StructureSymbol {
    pub fn from_word(ctx: &ThreadContext, symbol: Word) -> Result<Self, ObjectError> {
        let name = symbol_text(ctx, crate::symbol_name(ctx, symbol)?)?;
        let package = crate::symbol_package(ctx, symbol)?;
        let package = if package == Word::NIL {
            UNINTERNED_PACKAGE.to_owned()
        } else {
            crate::Package::from_word(package)
                .name(ctx)
                .and_then(|name| symbol_text(ctx, name))?
        };
        Ok(Self { package, name })
    }

    pub fn qualified_name(&self) -> String {
        format!("{}::{}", self.package, self.name)
    }
}

impl StructureRegistry {
    pub fn register(&mut self, symbol: StructureSymbol, description: StructureDescription) {
        let layout = description.layout.into();
        self.by_symbol.insert(symbol, layout);
        self.by_layout.insert(layout, description);
    }
}

/// The class registry key of a layout's class. No symbol name is spelled this way.
pub fn structure_layout_key(layout: crate::StructureLayout) -> String {
    format!("\u{1}STRUCTURE-LAYOUT/{}", u32::from(layout))
}

fn symbol_text(ctx: &ThreadContext, string: Word) -> Result<String, ObjectError> {
    let length = crate::string_length(ctx, string)?;
    (0..length)
        .map(|index| crate::string_ref(ctx, string, index))
        .collect()
}
