use std::sync::Arc;

use super::{
    BasicBlock, ControlError, ControlFlowBuilder, ControlFlowGraph, ExitTarget, FunctionFlow,
    OpenBlock, Terminator, validate_cleanup_owners, validate_successors,
};
use crate::arena::Arena;
use crate::ids::{BlockId, CleanupId, NodeId};

impl std::fmt::Debug for ControlFlowGraph {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ControlFlowGraph")
            .field("blocks", &self.blocks)
            .field("functions", &self.functions)
            .finish_non_exhaustive()
    }
}

/// An opaque HIR node identity issued by one form builder.
#[derive(Clone)]
pub struct IssuedNode {
    id: NodeId,
    slot: usize,
    owner: Arc<()>,
}

impl std::fmt::Debug for IssuedNode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IssuedNode")
            .field("id", &self.id)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl IssuedNode {
    /// Returns the HIR identity represented by this handle.
    #[must_use]
    pub const fn id(&self) -> NodeId {
        self.id
    }

    pub(crate) const fn new(id: NodeId, slot: usize, owner: Arc<()>) -> Self {
        Self { id, slot, owner }
    }

    pub(crate) const fn slot(&self) -> usize {
        self.slot
    }
    pub(crate) fn belongs_to(&self, owner: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.owner, owner)
    }
}

/// An opaque function identity issued by one control-flow builder.
#[derive(Clone, Debug)]
pub struct IssuedFunction {
    id: NodeId,
    owner: Arc<()>,
}

impl IssuedFunction {
    /// Returns the HIR function identity represented by this handle.
    #[must_use]
    pub const fn id(&self) -> NodeId {
        self.id
    }
}

/// An opaque block identity issued by one control-flow builder.
#[derive(Clone, Debug)]
pub struct IssuedBlock {
    id: BlockId,
    owner: Arc<()>,
}

/// An exit destination made from handles issued by the paired builders.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum IssuedExitTarget {
    /// A lexical BLOCK node.
    Block(IssuedNode),
    /// A local TAGBODY block.
    Tag(IssuedBlock),
    /// A function return target.
    Function(IssuedNode),
    /// A runtime-resolved THROW tag expression.
    Dynamic(IssuedNode),
}

/// A CFG terminator whose HIR references are builder-issued handles.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum IssuedTerminator {
    /// Transfer to a block issued by this control-flow builder.
    Jump(IssuedBlock),
    /// Branch according to a node issued by the paired form builder.
    Conditional {
        /// The branch condition.
        condition: IssuedNode,
        /// The target when the condition is true.
        if_true: IssuedBlock,
        /// The target when the condition is false.
        if_false: IssuedBlock,
    },
    /// Return values issued by the paired form builder.
    Return {
        /// Values in source order.
        values: Vec<IssuedNode>,
    },
    /// Leave through a semantic target after running cleanup records.
    NonLocalExit {
        /// The semantic exit target.
        target: IssuedExitTarget,
        /// The values carried by the exit, in order.
        values: Vec<IssuedNode>,
        /// Cleanup records to run before transferring control.
        cleanups: Vec<CleanupId>,
    },
    /// Mark a block as unreachable.
    Unreachable,
}

impl IssuedBlock {
    /// Returns the block identity represented by this handle.
    #[must_use]
    pub const fn id(&self) -> BlockId {
        self.id
    }
}

impl ControlFlowBuilder {
    /// Completes the graph after validating entries, terminators, edges, and ID bounds.
    ///
    /// # Errors
    ///
    /// Returns `ControlError` for missing entries or terminators, invalid successors,
    /// or exhausted IDs.
    pub fn finish(self) -> Result<ControlFlowGraph, ControlError> {
        let mut blocks = Arena::new(self.form);
        for open in self.blocks.into_values() {
            let expected = BlockId::try_from_index(self.form, blocks.len())?;
            let terminator = open
                .terminator
                .ok_or(ControlError::MissingTerminator(expected))?;
            blocks.allocate(BasicBlock {
                function: open.function,
                operations: open.operations,
                terminator,
            })?;
        }

        let mut functions = Vec::with_capacity(self.functions.len());
        for open in self.functions {
            let entry = open
                .entry
                .ok_or(ControlError::MissingEntry(open.function))?;
            functions.push(FunctionFlow {
                function: open.function,
                entry,
                blocks: open.blocks,
            });
        }
        validate_successors(&blocks, &functions)?;
        let function_slots = functions
            .iter()
            .enumerate()
            .map(|(slot, flow)| (flow.function, slot))
            .collect();
        Ok(ControlFlowGraph {
            blocks,
            functions,
            function_slots,
        })
    }

    /// Registers a node handle issued by the paired form builder.
    ///
    /// # Errors
    ///
    /// Returns `ForeignFunction` for a foreign node or `DuplicateFunction` if already registered.
    pub fn begin_function_issued(
        &mut self,
        function: &IssuedNode,
    ) -> Result<IssuedFunction, ControlError> {
        if !function.belongs_to(&self.node_owner) {
            return Err(ControlError::ForeignFunction(function.id));
        }
        self.register_function(function.id)?;
        Ok(IssuedFunction {
            id: function.id,
            owner: Arc::clone(&self.handle_owner),
        })
    }

    /// Allocates a block for a function handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `ForeignFunction`, `UnknownFunction`, or `Id` if ownership, registration,
    /// or block allocation fails.
    pub fn create_block_issued(
        &mut self,
        function: &IssuedFunction,
    ) -> Result<IssuedBlock, ControlError> {
        if !Arc::ptr_eq(&function.owner, &self.handle_owner) {
            return Err(ControlError::ForeignFunction(function.id));
        }
        let id = self.create_block_id(function.id)?;
        Ok(IssuedBlock {
            id,
            owner: Arc::clone(&self.handle_owner),
        })
    }

    /// Appends paired builder handles to an unterminated block.
    ///
    /// # Errors
    ///
    /// Returns `ControlError` when a block or node is foreign, the block is unknown,
    /// or the block is already terminated.
    pub fn append_operation_issued(
        &mut self,
        block: &IssuedBlock,
        node: &IssuedNode,
    ) -> Result<(), ControlError> {
        if !Arc::ptr_eq(&block.owner, &self.handle_owner) {
            return Err(ControlError::ForeignBlock(block.id));
        }
        if !node.belongs_to(&self.node_owner) {
            return Err(ControlError::ForeignNode(node.id));
        }
        let open = self.open_block_mut_issued(block)?;
        if open.terminator.is_some() {
            return Err(ControlError::BlockAlreadyTerminated(block.id));
        }
        open.operations.push(node.id);
        Ok(())
    }

    /// Sets a terminator on a block handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `ControlError` if a handle or reference is foreign, the block is invalid,
    /// or the block is already terminated.
    pub fn set_terminator_issued(
        &mut self,
        block: &IssuedBlock,
        terminator: IssuedTerminator,
    ) -> Result<(), ControlError> {
        if !Arc::ptr_eq(&block.owner, &self.handle_owner) {
            return Err(ControlError::ForeignBlock(block.id));
        }
        let terminator = self.terminator_from_issued(terminator)?;
        let open = self.open_block_mut_issued(block)?;
        if open.terminator.is_some() {
            return Err(ControlError::BlockAlreadyTerminated(block.id));
        }
        open.terminator = Some(terminator);
        Ok(())
    }

    fn terminator_from_issued(
        &self,
        terminator: IssuedTerminator,
    ) -> Result<Terminator, ControlError> {
        Ok(match terminator {
            IssuedTerminator::Jump(target) => Terminator::Jump(self.block_id(&target)?),
            IssuedTerminator::Conditional {
                condition,
                if_true,
                if_false,
            } => Terminator::Conditional {
                condition: self.node_id(&condition)?,
                if_true: self.block_id(&if_true)?,
                if_false: self.block_id(&if_false)?,
            },
            IssuedTerminator::Return { values } => Terminator::Return {
                values: values
                    .into_iter()
                    .map(|node| self.node_id(&node))
                    .collect::<Result<_, _>>()?,
            },
            IssuedTerminator::NonLocalExit {
                target,
                values,
                cleanups,
            } => {
                validate_cleanup_owners(self.form, &cleanups)?;
                let target = match target {
                    IssuedExitTarget::Block(node) => ExitTarget::Block(self.node_id(&node)?),
                    IssuedExitTarget::Tag(block) => ExitTarget::Tag(self.block_id(&block)?),
                    IssuedExitTarget::Function(node) => ExitTarget::Function(self.node_id(&node)?),
                    IssuedExitTarget::Dynamic(node) => ExitTarget::Dynamic(self.node_id(&node)?),
                };
                Terminator::NonLocalExit {
                    target,
                    values: values
                        .into_iter()
                        .map(|node| self.node_id(&node))
                        .collect::<Result<_, _>>()?,
                    cleanups,
                }
            }
            IssuedTerminator::Unreachable => Terminator::Unreachable,
        })
    }

    fn node_id(&self, node: &IssuedNode) -> Result<NodeId, ControlError> {
        if node.belongs_to(&self.node_owner) {
            Ok(node.id())
        } else {
            Err(ControlError::ForeignNode(node.id()))
        }
    }

    fn block_id(&self, block: &IssuedBlock) -> Result<BlockId, ControlError> {
        if Arc::ptr_eq(&block.owner, &self.handle_owner) {
            Ok(block.id())
        } else {
            Err(ControlError::ForeignBlock(block.id()))
        }
    }

    fn open_block_mut_issued(
        &mut self,
        block: &IssuedBlock,
    ) -> Result<&mut OpenBlock, ControlError> {
        self.blocks
            .get_mut(block.id)
            .ok_or(ControlError::UnknownBlock(block.id))
    }
}
