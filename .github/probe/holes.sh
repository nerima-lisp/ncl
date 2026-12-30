#!/usr/bin/env bash
# Each listed test must fail when the operation it depends on fails.
set -uo pipefail
status=0
check() {
  mutation=$1
  shift
  python3 .github/probe/mutate.py "$mutation"
  cargo test --locked -p ncl-sys --all-features --no-fail-fast -- "$@" > "/tmp/holes-$mutation.log" 2>&1
  git checkout -- packages/sys/src
  for name in "$@"; do
    line=$(grep -E "^test ([a-z_]+::)*$name \.\.\. " "/tmp/holes-$mutation.log" | head -1)
    echo "$mutation: ${line:-$name: not run}"
    case $line in *FAILED) ;; *) status=1 ;; esac
  done
}
check alloc code_lifecycle_and_write_bounds code_allocation_boundaries_and_metadata_accessors \
  registry_register_find_unregister prepared_registry_metadata_stays_hidden_and_is_removed_on_failure \
  registry_activation_waits_for_sealing_and_cache_synchronization published_machine_code_returns_42 \
  invoke_entry_delivers_context_and_function_object collection_forwards_function_tagged_frame_root_and_preserves_entry \
  direct_heap_wrappers_and_unregistered_code_errors_are_observable public_code_write_wrapper_reports_bounds
check decode map_decode_lookup_and_scan frame_chain_forwards_function_and_live_slots \
  frame_chain_keeps_return_pc_low_bits_for_safepoint_lookup \
  collection_forwards_function_tagged_frame_root_and_preserves_entry
check find map_decode_lookup_and_scan
exit $status
