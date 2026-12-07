//! Lower verified HIR to the current machine-independent IR.

mod availability;
mod checks;
mod control;
mod emit;
mod exits;
mod expr;
mod handlers;
mod lambda;
mod literal;
mod local_functions;
mod multiple_values;
mod ops;

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::{Display, Formatter};

use ncl_ir::{Function, FunctionId, HandlerRegion, HandlerRegionId, Param, Ty, ValueId};

use crate::form::{HirForm, Verified};
use crate::ids::{BlockId, NodeId};

use self::emit::{EmitBlock, MirEmitter};

/// The functions produced by lowering one HIR form.
#[derive(Clone, Debug)]
pub struct Lowered {
    /// The function for the lowered form itself.
    pub entry: Function,
    /// Nested lambda functions in lowering order.
    pub nested: Vec<Function>,
}

/// An error while translating HIR to the current IR instruction set.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LowerError {
    /// The form contains no expression roots.
    EmptyForm,
    /// A lambda's fixed parameter count exceeds the current MIR argument index.
    TooManyParameters {
        /// The lambda or local-function group that owns the signature.
        node: NodeId,
        /// The number of required and optional parameters.
        count: usize,
    },
    /// A closure's capture count exceeds the current MIR capture index.
    TooManyCaptures {
        /// The lambda or local-function group that owns the closure.
        node: NodeId,
        /// The number of captured bindings.
        count: usize,
    },
    /// A form has more nested functions than MIR function identities can name.
    TooManyFunctions {
        /// The number of nested functions, including the one that exceeded the limit.
        count: u64,
    },
    /// A call's argument count cannot be represented as the MIR argc fixnum.
    ArgumentCountOverflow {
        /// The number of arguments requested by the call.
        count: usize,
    },
    /// A constant's index cannot be represented by MIR's constant table index.
    ConstantTableIndexOverflow {
        /// The zero-based index of the constant that exceeded the limit.
        index: u64,
    },
    /// A lexical value is used outside a lowered binding.
    MissingLexicalValue(crate::ids::BindingId),
    /// A local function is used outside its lowered definition group.
    MissingLocalFunction(crate::ids::BindingId),
    /// A checked HIR value is unavailable in the current lowering state.
    UnmappedHirValue {
        /// The check node requesting the value.
        node: NodeId,
        /// The HIR value identity with no known producer.
        value: crate::ids::ValueId,
    },
    /// A cached node value is used outside a CFG block dominated by its definition.
    NodeValueNotAvailableInBlock {
        /// The reused node.
        node: NodeId,
        /// The block requesting the cached value, if in CFG lowering.
        use_block: Option<BlockId>,
        /// The block that first lowered the node, if any.
        definition_block: Option<BlockId>,
    },
    /// The requested node has no faithful representation in the current IR.
    Unrepresentable {
        /// The HIR node that cannot be represented.
        node: NodeId,
        /// The unsupported semantic operation.
        operation: &'static str,
    },
    /// The generated function failed the MIR verifier.
    InvalidMir(Vec<ncl_ir::VerifyError>),
    /// The MIR builder rejected an operation after verified HIR selected its inputs.
    MirBuilderFailure(MirBuilderOperation),
}

/// An operation rejected by the MIR builder during lowering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MirBuilderOperation {
    /// Positioning a block failed.
    Position,
    /// Emitting an operation failed.
    Push,
    /// Terminating a block failed.
    Terminate,
    /// Emitting an operation returned a result count different from the requested count.
    ResultArity,
}

impl Display for LowerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "HIR lowering failed: {self:?}")
    }
}

impl Error for LowerError {}

/// Lower one verified HIR form into an entry function and its nested functions.
///
/// # Errors
///
/// Returns [`LowerError`] when the HIR is invalid, a node cannot be represented,
/// or the generated MIR fails verification.
pub fn lower(verified: &Verified<'_>) -> Result<Lowered, LowerError> {
    let verified = *verified;
    let form = verified.form();
    let mut pool = FunctionPool::default();
    let mut lowering = FunctionLowerer::new(verified, &mut pool);
    let roots = form.roots();
    let Some((last, preceding)) = roots.split_last() else {
        return Err(LowerError::EmptyForm);
    };
    for root in preceding {
        if lowering.is_terminated() {
            break;
        }
        let _ = lowering.node(*root)?;
    }
    if !lowering.is_terminated() {
        let result = lowering.node(*last)?;
        if !lowering.is_terminated() {
            lowering.terminate(ncl_ir::Terminator::Return {
                values: vec![result],
            });
        }
    }
    let entry = lowering.finish()?;
    ncl_ir::verify(&entry).map_err(LowerError::InvalidMir)?;
    pool.functions.sort_by_key(|function| function.id);
    for function in &pool.functions {
        ncl_ir::verify(function).map_err(LowerError::InvalidMir)?;
    }
    Ok(Lowered {
        entry,
        nested: pool.functions,
    })
}

#[derive(Default)]
pub(super) struct FunctionPool {
    next_id: u32,
    functions: Vec<Function>,
}

impl FunctionPool {
    pub(super) fn allocate(&mut self) -> Result<FunctionId, LowerError> {
        let id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| LowerError::TooManyFunctions {
                count: u64::from(self.next_id) + 1,
            })?;
        self.next_id = id;
        Ok(FunctionId(id))
    }
}

pub(super) struct FunctionLowerer<'a> {
    pub(super) verified: Verified<'a>,
    pub(super) form: &'a HirForm,
    pub(super) pool: &'a mut FunctionPool,
    pub(in crate::lower) emitter: MirEmitter,
    pub(in crate::lower) current_block: EmitBlock,
    pub(super) created_blocks: Vec<ncl_ir::BlockId>,
    pub(super) block_successors: HashMap<ncl_ir::BlockId, Vec<ncl_ir::BlockId>>,
    pub(super) terminated_blocks: std::collections::HashSet<ncl_ir::BlockId>,
    pub(super) handler_regions: Vec<HandlerRegion>,
    pub(super) next_handler_region: u64,
    pub(super) active_handlers: Vec<HandlerRegionId>,
    pub(super) values: HashMap<NodeId, ValueId>,
    pub(super) hir_block: Option<BlockId>,
    pub(super) node_blocks: HashMap<NodeId, BlockId>,
    pub(super) dominance_contexts: Vec<DominanceContext>,
    pub(super) external_values_available: bool,
    pub(super) lexical_values: HashMap<crate::ids::BindingId, ValueId>,
    pub(super) lexical_cells: std::collections::HashSet<crate::ids::BindingId>,
    pub(super) local_functions: HashMap<crate::ids::BindingId, ValueId>,
    pub(super) local_function_cells: std::collections::HashSet<crate::ids::BindingId>,
    pub(super) block_targets: HashMap<NodeId, BlockTarget>,
    pub(super) tag_targets: HashMap<crate::ids::BlockId, (ncl_ir::BlockId, usize)>,
    pub(super) cleanup_forms: HashMap<crate::ids::CleanupId, Vec<NodeId>>,
    pub(super) literal_objects: HashMap<u32, ncl_ir::ConstantIndex>,
    pub(super) constant_count: u64,
    pub(super) branch_depth: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BlockTarget {
    pub(in crate::lower) block: EmitBlock,
    pub(super) active_depth: usize,
}

pub(super) struct DominanceContext {
    pub(super) entry: BlockId,
    pub(super) parent_block: BlockId,
    pub(super) dominators: HashMap<BlockId, HashSet<BlockId>>,
}

impl<'a> FunctionLowerer<'a> {
    fn new(verified: Verified<'a>, pool: &'a mut FunctionPool) -> Self {
        Self::for_function(verified, pool, FunctionId(0), "toplevel", Vec::new())
    }

    pub(super) fn for_function(
        verified: Verified<'a>,
        pool: &'a mut FunctionPool,
        id: FunctionId,
        name: impl Into<String>,
        params: Vec<Param>,
    ) -> Self {
        let form = verified.form();
        let (emitter, entry) = MirEmitter::new(id, name, params, vec![Ty::Word]);
        Self {
            verified,
            form,
            pool,
            emitter,
            current_block: entry,
            created_blocks: vec![entry.id()],
            block_successors: HashMap::new(),
            terminated_blocks: std::collections::HashSet::new(),
            handler_regions: Vec::new(),
            next_handler_region: 0,
            active_handlers: Vec::new(),
            values: HashMap::new(),
            hir_block: None,
            node_blocks: HashMap::new(),
            dominance_contexts: Vec::new(),
            external_values_available: false,
            lexical_values: HashMap::new(),
            lexical_cells: std::collections::HashSet::new(),
            local_functions: HashMap::new(),
            local_function_cells: std::collections::HashSet::new(),
            block_targets: HashMap::new(),
            tag_targets: HashMap::new(),
            cleanup_forms: HashMap::new(),
            literal_objects: HashMap::new(),
            constant_count: 0,
            branch_depth: 0,
        }
    }

    pub(super) fn finish(mut self) -> Result<Function, LowerError> {
        for region in self.handler_regions.drain(..) {
            self.emitter.add_handler_region(region);
        }
        self.emitter.finish().map_err(LowerError::MirBuilderFailure)
    }
}
