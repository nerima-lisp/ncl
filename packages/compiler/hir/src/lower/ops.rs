use ncl_ir::{Constant, Convert, OpKind, Ty, ValueId};

use crate::ids::NodeId;

use super::{FunctionLowerer, LowerError};

impl FunctionLowerer<'_> {
    pub(super) fn symbol_constant(&self, id: crate::ids::SymbolId) -> Constant {
        let symbol = self.verified.symbol(id);
        symbol.package().map_or_else(
            || Constant::UninternedSymbol {
                // The source expansion identity repeats across forms; SymbolId
                // is unique throughout the compilation unit and cannot alias.
                identity: id.index(),
                name: symbol.name().to_owned(),
            },
            |package| Constant::Symbol {
                package: package.to_owned(),
                name: symbol.name().to_owned(),
            },
        )
    }

    pub(super) fn argument_count(&mut self, count: usize) -> Result<ValueId, LowerError> {
        let count =
            i64::try_from(count).map_err(|_| LowerError::ArgumentCountOverflow { count })?;
        let raw = self.push_constant(Constant::Fixnum(count), Ty::I64)?;
        Ok(self.push_one(
            OpKind::Convert {
                op: ncl_ir::Convert::I64ToWord,
                value: raw,
            },
            Ty::Word,
        ))
    }

    pub(super) fn load_field(&mut self, object: ValueId, field: u32) -> ValueId {
        self.push_one(OpKind::LoadField { object, field }, Ty::Word)
    }

    pub(super) fn word_constant(&mut self, constant: Constant) -> Result<ValueId, LowerError> {
        self.push_constant(constant, Ty::Word)
    }

    pub(super) fn push_constant(
        &mut self,
        constant: Constant,
        ty: Ty,
    ) -> Result<ValueId, LowerError> {
        let index = self.add_constant(constant)?;
        Ok(self.push_one(OpKind::Const { result: index }, ty))
    }

    pub(super) fn coerce_to_word(
        &mut self,
        value: ValueId,
        conversion: Option<Convert>,
    ) -> ValueId {
        conversion.map_or(value, |op| {
            self.push_one(OpKind::Convert { op, value }, Ty::Word)
        })
    }

    pub(super) fn add_constant(
        &mut self,
        constant: Constant,
    ) -> Result<ncl_ir::ConstantIndex, LowerError> {
        let _ = u32::try_from(self.constant_count).map_err(|_| {
            LowerError::ConstantTableIndexOverflow {
                index: self.constant_count,
            }
        })?;
        self.constant_count += 1;
        Ok(self.emitter.constant(constant))
    }

    pub(super) fn push_one(&mut self, kind: OpKind, ty: Ty) -> ValueId {
        self.emitter.push(kind, ty)
    }

    pub(super) fn push_none(&mut self, kind: OpKind) {
        self.emitter.push_void(kind);
    }

    pub(super) const fn unsupported<T>(
        node: NodeId,
        operation: &'static str,
    ) -> Result<T, LowerError> {
        Err(LowerError::Unrepresentable { node, operation })
    }
}

pub(super) const SYMBOL_VALUE_FIELD: u32 = 0;
// This is ncl_object::layout::symbol_offset::FUNCTION in the runtime ABI.
pub(super) const SYMBOL_FUNCTION_FIELD: u32 = 1;
// This is ncl_object::layout::value_cell_offset::VALUE in the runtime ABI.
pub(super) const VALUE_CELL_VALUE_FIELD: u32 = 0;
