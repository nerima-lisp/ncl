use std::collections::HashSet;

use crate::form::{LambdaSignature, Verified};
use crate::ids::NodeId;
use crate::node::NodeKind;

fn append_defaults(signature: &LambdaSignature, nodes: &mut Vec<NodeId>) {
    nodes.extend(
        signature
            .optional
            .iter()
            .filter_map(|parameter| parameter.default),
    );
    nodes.extend(
        signature
            .keys
            .iter()
            .filter_map(|parameter| parameter.default),
    );
    nodes.extend(
        signature
            .aux
            .iter()
            .filter_map(|parameter| parameter.default),
    );
}

pub(super) fn default_subtrees(
    verified: Verified<'_>,
    signature: &LambdaSignature,
) -> HashSet<NodeId> {
    let mut pending = Vec::new();
    append_defaults(signature, &mut pending);
    let mut nodes = HashSet::new();
    while let Some(id) = pending.pop() {
        if !nodes.insert(id) {
            continue;
        }
        let node = verified.node(id);
        pending.extend(crate::verify::evaluation_children(id, node));
        if let NodeKind::Lambda { .. } = &node.kind
            && let Some(signature) = verified.form().lambda_signature_for_lambda(id)
        {
            append_defaults(signature, &mut pending);
        }
        if let NodeKind::LocalFunctions { definitions, .. } = &node.kind {
            for definition in definitions {
                if let Some(signature) = verified
                    .form()
                    .lambda_signature_for_local_function(definition.binding)
                {
                    append_defaults(signature, &mut pending);
                }
            }
        }
    }
    nodes
}
