use crate::{ObjectError, ThreadContext, Word};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub struct StructureRegistry {
    pub by_layout: HashMap<u32, StructureDescription>,
    pub by_symbol: HashMap<StructureSymbol, u32>,
    /// Layouts whose name no longer says which class it means: it was
    /// registered more than once, or its class was set by hand.
    redefined: HashSet<u32>,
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
            symbol_text(ctx, crate::Package::from_word(package).name(ctx)?)?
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
        if let Some(previous) = self.by_symbol.insert(symbol, layout)
            && previous != layout
        {
            self.redefined.extend([previous, layout]);
        }
        self.by_layout.insert(layout, description);
    }
}

impl crate::Runtime {
    /// Return the qualified and unqualified registry keys for a symbol.
    ///
    /// # Errors
    /// Returns an object error if the symbol or its package cannot be read.
    pub fn structure_class_names(
        &self,
        ctx: &ThreadContext,
        symbol: Word,
    ) -> Result<(String, String), ObjectError> {
        let name = StructureSymbol::from_word(ctx, symbol)?;
        Ok((name.qualified_name(), name.name))
    }

    /// Decide from layout numbers whether an object of `layout` is of the
    /// structure type named `symbol`.
    ///
    /// `None` when `symbol` names no structure layout, or when either name has
    /// been registered more than once or passed to
    /// [`Self::leave_structure_type_to_classes`]: the numbers then do not say
    /// which class a name means.
    #[must_use]
    pub fn structure_type_by_layout(
        &self,
        ctx: &ThreadContext,
        symbol: Word,
        layout: crate::StructureLayout,
    ) -> Option<bool> {
        let expected = self.structure_layout_for_symbol(ctx, symbol)?;
        let registry = self.structure_registry.lock().ok()?;
        let defined_once =
            |id: u32| registry.by_layout.contains_key(&id) && !registry.redefined.contains(&id);
        let decidable = defined_once(expected.into()) && defined_once(layout.into());
        drop(registry);
        if !decidable {
            return None;
        }
        Some(self.structure_layout_is_a(layout, expected))
    }

    /// Stop deciding the structure type `symbol` from layout numbers, because
    /// its class is being set by hand.
    ///
    /// # Errors
    /// Returns `Layout` if the structure registry lock is poisoned.
    pub fn leave_structure_type_to_classes(
        &self,
        ctx: &ThreadContext,
        symbol: Word,
    ) -> Result<(), ObjectError> {
        if let Some(layout) = self.structure_layout_for_symbol(ctx, symbol) {
            self.structure_registry
                .lock()
                .map_err(|_| ObjectError::Layout)?
                .redefined
                .insert(layout.into());
        }
        Ok(())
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
