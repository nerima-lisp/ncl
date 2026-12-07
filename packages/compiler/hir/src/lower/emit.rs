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
    current: BlockId,
    terminated: std::collections::HashSet<BlockId>,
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
                current: entry.id(),
                terminated: std::collections::HashSet::new(),
            },
            entry,
        )
    }

    pub(super) const fn fresh_value(&mut self) -> ValueId {
        self.builder.fresh_value()
    }

    pub(super) fn create_block(&mut self, params: Vec<(Ty, ValueId)>) -> EmitBlock {
        let block = EmitBlock {
            id: self.builder.create_block(params),
        };
        self.current = block.id();
        block
    }

    pub(super) fn position(&mut self, block: EmitBlock) {
        if self.builder.position_at(block.id()).is_err() {
            self.record_failure(MirBuilderOperation::Position);
        } else {
            self.current = block.id();
        }
    }

    pub(super) fn push(&mut self, kind: OpKind, ty: Ty) -> ValueId {
        if self.terminated.contains(&self.current) {
            self.record_failure(MirBuilderOperation::Push);
            return self.builder.fresh_value();
        }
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
        if self.terminated.contains(&self.current) {
            self.record_failure(MirBuilderOperation::Push);
            return;
        }
        if self.builder.push_op(kind, &[]).is_err() {
            self.record_failure(MirBuilderOperation::Push);
        }
    }

    pub(super) fn terminate(&mut self, terminator: Terminator) {
        if !self.terminated.insert(self.current) {
            self.record_failure(MirBuilderOperation::Terminate);
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emitter_rejects_operations_after_termination() {
        let (mut emitter, _) = MirEmitter::new(FunctionId(0), "test", vec![], vec![]);
        emitter.terminate(Terminator::Unreachable);
        emitter.push_void(OpKind::Safepoint);
        assert!(matches!(emitter.finish(), Err(MirBuilderOperation::Push)));
    }

    #[test]
    fn emitter_rejects_a_second_terminator() {
        let (mut emitter, _) = MirEmitter::new(FunctionId(0), "test", vec![], vec![]);
        emitter.terminate(Terminator::Unreachable);
        emitter.terminate(Terminator::Unreachable);
        assert!(matches!(
            emitter.finish(),
            Err(MirBuilderOperation::Terminate)
        ));
    }
}
