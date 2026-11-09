use ncl_ir::{
    BlockId, Constant, ConstantIndex, Function, FunctionBuilder, FunctionId, HandlerRegion, OpKind,
    Param, Terminator, Ty, ValueId,
};

use super::MirBuilderOperation;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct EmitBlock {
    id: BlockId,
}

impl EmitBlock {
    pub(super) const fn id(self) -> BlockId {
        self.id
    }
}

pub(super) struct MirEmitter {
    builder: FunctionBuilder,
    failure: Option<MirBuilderOperation>,
}

impl MirEmitter {
    pub(super) fn new(
        id: FunctionId,
        name: impl Into<String>,
        params: Vec<Param>,
        return_types: Vec<Ty>,
    ) -> (Self, EmitBlock) {
        let entry = EmitBlock { id: BlockId(0) };
        (
            Self {
                builder: FunctionBuilder::new(id, name, params, return_types),
                failure: None,
            },
            entry,
        )
    }

    pub(super) const fn fresh_value(&mut self) -> ValueId {
        self.builder.fresh_value()
    }

    pub(super) fn create_block(&mut self, params: Vec<(Ty, ValueId)>) -> EmitBlock {
        EmitBlock {
            id: self.builder.create_block(params),
        }
    }

    pub(super) fn position(&mut self, block: EmitBlock) {
        if self.builder.position_at(block.id()).is_err() {
            self.record_failure(MirBuilderOperation::Position);
        }
    }

    pub(super) fn push(&mut self, kind: OpKind, ty: Ty) -> ValueId {
        let Ok(values) = self.builder.push_op(kind, &[ty]) else {
            self.record_failure(MirBuilderOperation::Push);
            return self.builder.fresh_value();
        };
        if let [value] = values.as_slice() {
            *value
        } else {
            self.record_failure(MirBuilderOperation::ResultArity);
            self.builder.fresh_value()
        }
    }

    pub(super) fn push_void(&mut self, kind: OpKind) {
        if self.builder.push_op(kind, &[]).is_err() {
            self.record_failure(MirBuilderOperation::Push);
        }
    }

    pub(super) fn terminate(&mut self, terminator: Terminator) {
        if self.builder.terminate(terminator).is_err() {
            self.record_failure(MirBuilderOperation::Terminate);
        }
    }

    pub(super) fn constant(&mut self, constant: Constant) -> ConstantIndex {
        self.builder.add_constant(constant)
    }

    pub(super) fn add_handler_region(&mut self, region: HandlerRegion) {
        self.builder.add_handler_region(region);
    }

    pub(super) fn finish(self) -> Result<Function, MirBuilderOperation> {
        match self.failure {
            Some(failure) => Err(failure),
            None => Ok(self.builder.finish()),
        }
    }

    const fn record_failure(&mut self, failure: MirBuilderOperation) {
        if self.failure.is_none() {
            self.failure = Some(failure);
        }
    }
}
