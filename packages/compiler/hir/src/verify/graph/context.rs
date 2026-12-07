use std::collections::HashSet;

use crate::ids::{CleanupId, NodeId};

#[derive(Clone)]
pub(super) struct Context {
    pub(super) cleanups: Vec<Vec<CleanupId>>,
    pub(super) tagbodies: HashSet<NodeId>,
    pub(super) nonlocal_tagbodies: HashSet<NodeId>,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            cleanups: vec![Vec::new()],
            tagbodies: HashSet::new(),
            nonlocal_tagbodies: HashSet::new(),
        }
    }
}

pub(super) fn merge_context(target: &mut Option<Context>, incoming: Context) {
    if let Some(target) = target {
        for stack in incoming.cleanups {
            if !target.cleanups.contains(&stack) {
                target.cleanups.push(stack);
            }
        }
        target
            .tagbodies
            .retain(|id| incoming.tagbodies.contains(id));
        target
            .nonlocal_tagbodies
            .extend(incoming.nonlocal_tagbodies.iter().copied());
    } else {
        *target = Some(incoming);
    }
}
