//! Structural verification for one form of semantic HIR.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::binding::{BindingEnvironment, ScopeId};
use crate::cl_type::TypeArena;
use crate::control::ControlFlowGraph;
use crate::ids::{
    BindingId, BlockId, CleanupId, CompilationUnitId, FormId, IdError, NodeId, SourceOriginId,
    SymbolId, TypeId, TypeSpecConstId, ValueId,
};
use crate::node::NodeArena;
use crate::policy::OptimizationPolicy;
use crate::source::SourceOrigins;

#[path = "verify/control.rs"]
mod control;
#[path = "verify/facts.rs"]
mod facts;
#[path = "verify/graph.rs"]
mod graph;
pub(crate) use graph::evaluation_children;
#[path = "verify/references.rs"]
mod references;
#[path = "verify/structure.rs"]
mod structure;

pub use facts::*;

/// Exact identity indices supplied by the compilation-unit and form tables.
#[derive(Clone, Copy, Debug)]
pub struct VerifyResources<'a> {
    compilation_unit: CompilationUnitId,
    symbols: &'a HashSet<SymbolId>,
    values: &'a HashSet<ValueId>,
    value_producers: &'a HashMap<ValueId, NodeId>,
    type_spec_constants: &'a HashSet<TypeSpecConstId>,
}

impl<'a> VerifyResources<'a> {
    /// Supplies the exact interned IDs present in the related identity tables.
    #[must_use]
    pub const fn new(
        compilation_unit: CompilationUnitId,
        symbols: &'a HashSet<SymbolId>,
        values: &'a HashSet<ValueId>,
        value_producers: &'a HashMap<ValueId, NodeId>,
        type_spec_constants: &'a HashSet<TypeSpecConstId>,
    ) -> Self {
        Self {
            compilation_unit,
            symbols,
            values,
            value_producers,
            type_spec_constants,
        }
    }
}

/// HIR data and resource bounds for one form.
#[derive(Debug)]
pub struct VerifyInput<'a> {
    /// The top-level form being checked.
    pub form: FormId,
    /// Semantic node arena for the form.
    pub nodes: &'a NodeArena,
    /// Top-level expression roots that seed independent evaluation paths.
    pub roots: &'a [NodeId],
    /// Function-signature defaults evaluated in their owning function bodies.
    pub function_default_edges: &'a [(NodeId, NodeId)],
    /// Type lattice for the form.
    pub types: &'a TypeArena,
    /// Lexical bindings and scopes for the form.
    pub bindings: &'a BindingEnvironment,
    /// Control-flow graph for the form.
    pub control_flow: &'a ControlFlowGraph,
    /// Source origins for the form.
    pub origins: &'a SourceOrigins,
    /// Cached facts and current source epochs.
    pub facts: &'a FactStore,
    /// Epochs after all preceding passes.
    pub epochs: FactEpochs,
    /// Active check policy.
    pub policy: OptimizationPolicy,
    /// Exact IDs present in the compilation-unit and form-local identity tables.
    pub resources: VerifyResources<'a>,
}

/// A structural invariant rejected by the HIR verifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VerifyError {
    /// A typed identity index exceeded its supported range.
    Id(IdError),
    /// An arena or resource table has a different owner.
    WrongForm,
    /// A symbol is foreign or outside the symbol table.
    InvalidSymbol(SymbolId),
    /// A node identity does not resolve.
    InvalidNode(NodeId),
    /// A node participates in a cyclic evaluation graph.
    CyclicNode(NodeId),
    /// A type identity does not resolve.
    InvalidType(TypeId),
    /// A lexical binding identity does not resolve.
    InvalidBinding(BindingId),
    /// A scope does not resolve or is not a valid descendant.
    InvalidScope(ScopeId),
    /// A basic block does not resolve.
    InvalidBlock(BlockId),
    /// A source origin does not resolve.
    InvalidOrigin(SourceOriginId),
    /// An SSA value is outside the form-local table.
    InvalidValue(ValueId),
    /// A `CheckType` value has no registered producer node.
    MissingValueProducer(NodeId),
    /// A `CheckType` producer does not execute earlier in the same lexical scope.
    InvalidValueProducer {
        /// The type-check node.
        check: NodeId,
        /// The mapped producer node.
        producer: NodeId,
    },
    /// A type-specifier constant is outside the form-local pool.
    InvalidTypeSpecConstant(TypeSpecConstId),
    /// A cleanup has no matching UNWIND-PROTECT node.
    InvalidCleanup(CleanupId),
    /// A non-local exit lists a cleanup that does not enclose it.
    CleanupNotEnclosingExit {
        /// The exit node.
        node: NodeId,
        /// The cleanup that is not active at the exit.
        cleanup: CleanupId,
    },
    /// The exit's cleanup sequence does not match the regions it crosses.
    CleanupStackMismatch {
        /// The exit node.
        node: NodeId,
    },
    /// A lexical assignment is absent from its binding's write set.
    MissingBindingWrite {
        /// The binding being assigned.
        binding: BindingId,
        /// The assignment node missing from the binding's write set.
        node: NodeId,
    },
    /// A variable reference does not resolve to the visible binding.
    InvisibleVariable {
        /// The reference node.
        node: NodeId,
        /// The binding that is not visible.
        binding: BindingId,
    },
    /// A local function reference does not resolve to the visible binding.
    InvisibleFunction {
        /// The function reference node.
        node: NodeId,
        /// The local function binding that is not visible.
        binding: BindingId,
    },
    /// Scope metadata is inconsistent with lexical bindings.
    InvalidBindingScopes(NodeId),
    /// A non-local exit uses an invalid or unsupported target kind.
    InvalidExitTarget(NodeId),
    /// GO names a block that is not a TAGBODY tag.
    InvalidTagTarget(BlockId),
    /// A function flow or its entry declaration is inconsistent.
    InvalidFunctionFlow(NodeId),
    /// A TAGBODY CFG returns values instead of completing the tagbody.
    TagbodyReturnValues(BlockId),
    /// A check has no unique success/failure conditional edge.
    InvalidCheckEdges(NodeId),
    /// `CheckType` diagnostic origin differs from the node origin.
    CheckTypeOriginMismatch(NodeId),
    /// A cached fact was made against an older source epoch.
    StaleFact(FactId),
    /// A cached fact has an invalid provenance origin.
    InvalidFactOrigin(FactId),
    /// Unknown or unproven evidence claims to remove a type check.
    UnprovenCheckElision(FactId),
    /// A check-elision proof contradicts policy or the type lattice.
    InvalidCheckElision(FactId),
    /// Advancing a source epoch would overflow.
    EpochOverflow(FactDomain),
}

impl Display for VerifyError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "HIR verification failed: {self:?}")
    }
}

impl Error for VerifyError {}

impl From<IdError> for VerifyError {
    fn from(error: IdError) -> Self {
        Self::Id(error)
    }
}

/// Verifies identities, scopes, CFG edges, source origins, checks, and facts.
///
/// Symbol, value, and type-specifier tables use dense append-only identities.
/// A `CheckType` true edge is success; its false edge is the runtime type-error path.
///
/// # Errors
///
/// Returns the first invalid identity, lexical reference, edge, or stale fact.
pub fn verify(input: VerifyInput<'_>) -> Result<(), VerifyError> {
    let mut verifier = Verifier {
        input,
        cleanups: HashSet::new(),
        tag_blocks: HashMap::new(),
        check_edges: HashMap::new(),
    };
    verifier.owners()?;
    verifier.origins()?;
    verifier.types()?;
    verifier.prepare_cleanups()?;
    verifier.nodes()?;
    let check_edges = verifier.cfg()?;
    verifier.check_edges = check_edges;
    verifier.check_edges()?;
    verifier.verify_node_graph()?;
    verifier.verify_facts()
}

struct Verifier<'a> {
    input: VerifyInput<'a>,
    cleanups: HashSet<CleanupId>,
    tag_blocks: HashMap<BlockId, NodeId>,
    check_edges: HashMap<NodeId, usize>,
}
