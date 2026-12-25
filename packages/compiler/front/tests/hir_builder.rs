//! Integration tests for the front-end HIR builder and MIR bridge.

#[path = "support/forms.rs"]
mod forms;

mod hir_builder {
    mod basic;
    mod binding_edges;
    mod bindings;
    mod bridge_errors;
    mod closures;
    mod common;
    mod control;
    mod coverage_edges;
    mod declarations;
    mod dynamic_control;
    mod functions;
    mod identities;
    mod literal_lowering;
    mod literals;
    mod lowering_coverage_control;
    mod lowering_coverage_followup;
    mod lowering_coverage_lambda;
    mod lowering_coverage_literals;
    mod lowering_followup;
    mod lowering_hir_coverage_followup;
    mod lowering_paths;
    mod lowering_review;
    mod multiple_values;
    mod nil_array_literals;
    mod pathname_and_global;
    mod source_results;
    mod types;
    mod unsupported;
}
