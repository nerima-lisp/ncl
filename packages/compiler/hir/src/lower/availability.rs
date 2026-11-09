use crate::ids::BlockId;

use super::FunctionLowerer;

impl FunctionLowerer<'_> {
    pub(super) fn node_available_in_block(
        &self,
        use_block: Option<BlockId>,
        definition_block: Option<BlockId>,
    ) -> bool {
        match (definition_block, use_block) {
            (Some(definition), Some(use_block)) => {
                let Some(definition_context_index) = self
                    .dominance_contexts
                    .iter()
                    .rposition(|context| context.dominators.contains_key(&definition))
                else {
                    return false;
                };
                if definition_context_index == self.dominance_contexts.len() - 1 {
                    return self.dominance_contexts.last().is_some_and(|context| {
                        context
                            .dominators
                            .get(&use_block)
                            .is_some_and(|dominators| dominators.contains(&definition))
                    });
                }
                self.dominance_contexts
                    .iter()
                    .skip(definition_context_index)
                    .zip(
                        self.dominance_contexts
                            .iter()
                            .skip(definition_context_index + 1),
                    )
                    .enumerate()
                    .all(|(link_index, (parent, child))| {
                        parent.dominators.get(&child.parent_block).is_some_and(
                            |parent_dominators| {
                                parent_dominators.contains(&parent.entry)
                                    && (link_index != 0 || parent_dominators.contains(&definition))
                            },
                        )
                    })
                    && self.dominance_contexts.last().is_some_and(|context| {
                        context
                            .dominators
                            .get(&use_block)
                            .is_some_and(|dominators| dominators.contains(&context.entry))
                    })
            }
            (None, Some(use_block)) if self.external_values_available => {
                self.dominance_contexts.last().is_some_and(|context| {
                    context
                        .dominators
                        .get(&use_block)
                        .is_some_and(|dominators| dominators.contains(&context.entry))
                })
            }
            (Some(_), None) | (None, Some(_)) => false,
            (None, None) => true,
        }
    }
}
