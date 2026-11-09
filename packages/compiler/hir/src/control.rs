//! Structured non-local exits and per-form control-flow graphs.

#[path = "control/dominance.rs"]
mod dominance;
#[path = "control/issued.rs"]
mod issued;
pub use issued::{IssuedBlock, IssuedExitTarget, IssuedFunction, IssuedNode, IssuedTerminator};

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::sync::Arc;

use crate::arena::{Arena, validated_index_to_usize};
use crate::ids::{BlockId, CleanupId, FormId, IdError, NodeId};

/// The target carried by an exit that may cross a function boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ExitTarget {
    /// A lexical BLOCK node.
    Block(NodeId),
    /// A local TAGBODY block.
    Tag(BlockId),
    /// A function return target.
    Function(NodeId),
    /// A runtime-resolved THROW tag expression.
    Dynamic(NodeId),
}

/// A basic-block terminator.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Terminator {
    /// Transfer to `target`, the block's only successor.
    Jump(BlockId),
    /// Branch according to a Lisp truth value.
    Conditional {
        /// The branch condition.
        condition: NodeId,
        /// The target when the condition is non-NIL.
        if_true: BlockId,
        /// The target when the condition is NIL.
        if_false: BlockId,
    },
    /// Return the listed values in order.
    Return {
        /// Values in source order.
        values: Vec<NodeId>,
    },
    /// Leave through a non-local target after running cleanup records.
    NonLocalExit {
        /// The semantic exit target.
        target: ExitTarget,
        /// The values carried by the exit, in order.
        values: Vec<NodeId>,
        /// Cleanup records to run before transferring control.
        cleanups: Vec<CleanupId>,
    },
    /// A block with no reachable continuation.
    Unreachable,
}

/// A completed basic block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasicBlock {
    function: NodeId,
    operations: Vec<NodeId>,
    terminator: Terminator,
}

impl BasicBlock {
    /// Returns the function node that owns this block.
    #[must_use]
    pub const fn function(&self) -> NodeId {
        self.function
    }

    /// Returns the operations in this block in execution order.
    #[must_use]
    pub fn operations(&self) -> &[NodeId] {
        &self.operations
    }

    /// Returns this block's unique terminator.
    #[must_use]
    pub const fn terminator(&self) -> &Terminator {
        &self.terminator
    }
}

/// The blocks belonging to one function in the form's CFG.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionFlow {
    function: NodeId,
    entry: BlockId,
    blocks: Vec<BlockId>,
}

impl FunctionFlow {
    /// Returns the HIR node identifying this function.
    #[must_use]
    pub const fn function(&self) -> NodeId {
        self.function
    }

    /// Returns the entry block.
    #[must_use]
    pub const fn entry(&self) -> BlockId {
        self.entry
    }

    /// Returns all blocks in allocation order.
    #[must_use]
    pub fn blocks(&self) -> &[BlockId] {
        &self.blocks
    }
}

/// A completed CFG sharing one block arena across all functions in a form.
pub struct ControlFlowGraph {
    blocks: Arena<BasicBlock, BlockId>,
    functions: Vec<FunctionFlow>,
    function_slots: HashMap<NodeId, usize>,
}

impl ControlFlowGraph {
    /// Returns a block when `id` belongs to this graph.
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&BasicBlock> {
        self.blocks.get(id)
    }

    pub(crate) fn block_by_validated_id(&self, id: BlockId) -> &BasicBlock {
        self.blocks
            .get_by_validated_slot(validated_index_to_usize(id.index()))
    }

    /// Returns the flow record for a function node.
    #[must_use]
    pub fn function(&self, function: NodeId) -> Option<&FunctionFlow> {
        self.functions.iter().find(|flow| flow.function == function)
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "verification checks each TAGBODY has an indexed function flow"
    )]
    pub(crate) fn function_by_validated_node(&self, function: NodeId) -> &FunctionFlow {
        // check-added-lines: allow(index) verifier requires every TAGBODY node to have a registered flow
        let slot = self.function_slots[&function];
        // check-added-lines: allow(index) finish builds these slots from the functions vector
        &self.functions[slot]
    }

    pub(crate) fn dominators_by_validated_node(
        &self,
        function: NodeId,
    ) -> HashMap<BlockId, HashSet<BlockId>> {
        dominance::compute(self, self.function_by_validated_node(function))
    }

    /// Returns all function-flow records in declaration order.
    #[must_use]
    pub fn functions(&self) -> &[FunctionFlow] {
        &self.functions
    }

    /// Returns the dominator set for every block in `function`'s control flow.
    ///
    /// Unreachable blocks are dominated only by themselves. Returns `None` if
    /// `function` has no registered control-flow graph.
    #[must_use]
    pub fn dominators(&self, function: NodeId) -> Option<HashMap<BlockId, HashSet<BlockId>>> {
        let flow = self.function(function)?;
        Some(dominance::compute(self, flow))
    }
}

/// Errors from constructing or validating a control-flow graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ControlError {
    /// A block or reference index exceeded the supported range.
    Id(IdError),
    /// A function node belongs to another form.
    ForeignFunction(NodeId),
    /// The same function node was registered more than once.
    DuplicateFunction(NodeId),
    /// No function with this node identity was registered.
    UnknownFunction(NodeId),
    /// A basic block belongs to another form.
    ForeignBlock(BlockId),
    /// A block does not exist in the graph.
    UnknownBlock(BlockId),
    /// A HIR node belongs to another form.
    ForeignNode(NodeId),
    /// A cleanup identity belongs to another form.
    ForeignCleanup(CleanupId),
    /// The block already has a terminator.
    BlockAlreadyTerminated(BlockId),
    /// A function has no entry block.
    MissingEntry(NodeId),
    /// A block has no terminator.
    MissingTerminator(BlockId),
    /// An edge targets a block outside its function.
    InvalidSuccessor {
        /// The block containing the invalid edge.
        source: BlockId,
        /// The edge's target block.
        target: BlockId,
    },
}

impl Display for ControlError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "control-flow error: {self:?}")
    }
}

impl Error for ControlError {}

impl From<IdError> for ControlError {
    fn from(error: IdError) -> Self {
        Self::Id(error)
    }
}

#[derive(Clone, Debug)]
struct OpenBlock {
    function: NodeId,
    operations: Vec<NodeId>,
    terminator: Option<Terminator>,
}

#[derive(Clone, Debug)]
struct OpenFunctionFlow {
    function: NodeId,
    entry: Option<BlockId>,
    blocks: Vec<BlockId>,
}

/// A builder that allocates unique block identities across a whole form.
#[derive(Debug)]
pub struct ControlFlowBuilder {
    form: FormId,
    blocks: Arena<OpenBlock, BlockId>,
    functions: Vec<OpenFunctionFlow>,
    handle_owner: Arc<()>,
    node_owner: Arc<()>,
}

impl ControlFlowBuilder {
    /// Creates a builder for one top-level form.
    #[must_use]
    pub fn new(form: FormId) -> Self {
        Self::new_with_node_owner(form, Arc::new(()))
    }

    pub(crate) fn new_with_node_owner(form: FormId, node_owner: Arc<()>) -> Self {
        Self {
            form,
            blocks: Arena::new(form),
            functions: Vec::new(),
            handle_owner: Arc::new(()),
            node_owner,
        }
    }

    /// Registers a same-form function, rejecting foreign or duplicate identities.
    ///
    /// # Errors
    ///
    /// Returns `ForeignFunction` for a foreign node or `DuplicateFunction` if already registered.
    pub fn begin_function(&mut self, function: NodeId) -> Result<(), ControlError> {
        if function.form() != self.form {
            return Err(ControlError::ForeignFunction(function));
        }
        self.register_function(function)
    }

    fn register_function(&mut self, function: NodeId) -> Result<(), ControlError> {
        if self.functions.iter().any(|flow| flow.function == function) {
            return Err(ControlError::DuplicateFunction(function));
        }
        self.functions.push(OpenFunctionFlow {
            function,
            entry: None,
            blocks: Vec::new(),
        });
        Ok(())
    }

    /// Allocates a registered function's block; its first block becomes the entry.
    ///
    /// # Errors
    ///
    /// Returns `ForeignFunction`, `UnknownFunction`, or `Id` if ownership, registration,
    /// or block allocation fails.
    pub fn create_block(&mut self, function: NodeId) -> Result<BlockId, ControlError> {
        if function.form() != self.form {
            return Err(ControlError::ForeignFunction(function));
        }
        self.create_block_id(function)
    }

    fn create_block_id(&mut self, function: NodeId) -> Result<BlockId, ControlError> {
        let flow = self
            .functions
            .iter_mut()
            .find(|flow| flow.function == function)
            .ok_or(ControlError::UnknownFunction(function))?;
        let block = self.blocks.allocate(OpenBlock {
            function,
            operations: Vec::new(),
            terminator: None,
        })?;
        if flow.entry.is_none() {
            flow.entry = Some(block);
        }
        flow.blocks.push(block);
        Ok(block)
    }

    /// Appends a same-form node to an unterminated block, rejecting invalid references.
    ///
    /// # Errors
    ///
    /// Returns `ControlError` when a node or block is foreign or unknown, or when
    /// the block is already terminated.
    pub fn append_operation(&mut self, block: BlockId, node: NodeId) -> Result<(), ControlError> {
        if node.form() != self.form {
            return Err(ControlError::ForeignNode(node));
        }
        let open = self.open_block_mut(block)?;
        if open.terminator.is_some() {
            return Err(ControlError::BlockAlreadyTerminated(block));
        }
        open.operations.push(node);
        Ok(())
    }

    /// Sets a block's unique terminator, rejecting foreign references and reassignment.
    ///
    /// # Errors
    ///
    /// Returns `ControlError` when a reference or block is foreign or invalid, or
    /// when the block is already terminated.
    pub fn set_terminator(
        &mut self,
        block: BlockId,
        terminator: Terminator,
    ) -> Result<(), ControlError> {
        validate_terminator_references(self.form, &terminator)?;
        let open = self.open_block_mut(block)?;
        if open.terminator.is_some() {
            return Err(ControlError::BlockAlreadyTerminated(block));
        }
        open.terminator = Some(terminator);
        Ok(())
    }

    fn open_block_mut(&mut self, block: BlockId) -> Result<&mut OpenBlock, ControlError> {
        if block.form() != self.form {
            return Err(ControlError::ForeignBlock(block));
        }
        self.blocks
            .get_mut(block)
            .ok_or(ControlError::UnknownBlock(block))
    }
}

fn validate_terminator_references(
    form: FormId,
    terminator: &Terminator,
) -> Result<(), ControlError> {
    match terminator {
        Terminator::Jump(target) => validate_block_owner(form, *target),
        Terminator::Conditional {
            condition,
            if_true,
            if_false,
        } => {
            validate_node_owner(form, *condition)?;
            validate_block_owner(form, *if_true)?;
            validate_block_owner(form, *if_false)
        }
        Terminator::Return { values } => {
            for value in values {
                validate_node_owner(form, *value)?;
            }
            Ok(())
        }
        Terminator::NonLocalExit {
            target,
            values,
            cleanups,
        } => {
            validate_target_owner(form, *target)?;
            for value in values {
                validate_node_owner(form, *value)?;
            }
            validate_cleanup_owners(form, cleanups)?;
            Ok(())
        }
        Terminator::Unreachable => Ok(()),
    }
}

pub(super) fn validate_cleanup_owners(
    form: FormId,
    cleanups: &[CleanupId],
) -> Result<(), ControlError> {
    for cleanup in cleanups {
        if cleanup.form() != form {
            return Err(ControlError::ForeignCleanup(*cleanup));
        }
    }
    Ok(())
}

fn validate_target_owner(form: FormId, target: ExitTarget) -> Result<(), ControlError> {
    match target {
        ExitTarget::Block(node) | ExitTarget::Function(node) | ExitTarget::Dynamic(node) => {
            validate_node_owner(form, node)
        }
        ExitTarget::Tag(block) => validate_block_owner(form, block),
    }
}

fn validate_node_owner(form: FormId, node: NodeId) -> Result<(), ControlError> {
    if node.form() == form {
        Ok(())
    } else {
        Err(ControlError::ForeignNode(node))
    }
}

fn validate_block_owner(form: FormId, block: BlockId) -> Result<(), ControlError> {
    if block.form() == form {
        Ok(())
    } else {
        Err(ControlError::ForeignBlock(block))
    }
}

fn validate_successors(
    blocks: &Arena<BasicBlock, BlockId>,
    functions: &[FunctionFlow],
) -> Result<(), ControlError> {
    for flow in functions {
        for source in &flow.blocks {
            let block = blocks
                .get(*source)
                .ok_or(ControlError::UnknownBlock(*source))?;
            for target in terminator_blocks(&block.terminator).into_iter().flatten() {
                let successor = blocks.get(target).ok_or(ControlError::InvalidSuccessor {
                    source: *source,
                    target,
                })?;
                if successor.function != flow.function {
                    return Err(ControlError::InvalidSuccessor {
                        source: *source,
                        target,
                    });
                }
            }
        }
    }
    Ok(())
}

const fn terminator_blocks(terminator: &Terminator) -> [Option<BlockId>; 2] {
    match terminator {
        Terminator::Jump(target) => [Some(*target), None],
        Terminator::Conditional {
            if_true, if_false, ..
        } => [Some(*if_true), Some(*if_false)],
        Terminator::Return { .. } | Terminator::NonLocalExit { .. } | Terminator::Unreachable => {
            [None, None]
        }
    }
}
