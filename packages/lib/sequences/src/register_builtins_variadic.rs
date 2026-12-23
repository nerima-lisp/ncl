use super::super::register_extra::{
    adjoin_entry, assoc_entry, every_entry, intersection_entry, map_entry, map_into_entry,
    mapc_entry, mapcan_entry, mapcar_entry, mapcon_entry, mapl_entry, maplist_entry, member_entry,
    merge_entry, notany_entry, notevery_entry, nsublis_entry, nsubst_entry, nsubst_if_entry,
    nsubst_if_not_entry, nsubstitute_entry, nsubstitute_if_entry, nsubstitute_if_not_entry,
    rassoc_entry, reduce_entry, remove_duplicates_entry, remove_entry, remove_if_entry,
    remove_if_not_entry, set_difference_entry, set_exclusive_or_entry, some_entry, sort_entry,
    stable_sort_entry, sublis_entry, subsetp_entry, subst_entry, subst_if_entry,
    subst_if_not_entry, substitute_entry, substitute_if_entry, substitute_if_not_entry,
    union_entry,
};
use super::super::{
    OBJECT, ONE_OBJECT, Parameter, TWO_OBJECTS, count_entry, count_if_entry, count_if_not_entry,
    find_entry, find_if_entry, find_if_not_entry, keyed, mismatch_entry, position_entry,
    position_if_entry, position_if_not_entry, register_adapted, search_entry, spread,
};
use ncl_object::{ObjectError, Runtime, ThreadContext};

const THREE_OBJECTS: &[Parameter] = &[OBJECT, OBJECT, OBJECT];
const FOUR_OBJECTS: &[Parameter] = &[OBJECT, OBJECT, OBJECT, OBJECT];

/// Register the builtins that take keyword or spread arguments.
pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    for (name, function, descriptor) in [
        (
            "FIND",
            find_entry as ncl_object::RustBuiltin,
            keyed(TWO_OBJECTS),
        ),
        ("FIND-IF", find_if_entry, keyed(TWO_OBJECTS)),
        ("FIND-IF-NOT", find_if_not_entry, keyed(TWO_OBJECTS)),
        ("POSITION", position_entry, keyed(TWO_OBJECTS)),
        ("POSITION-IF", position_if_entry, keyed(TWO_OBJECTS)),
        ("POSITION-IF-NOT", position_if_not_entry, keyed(TWO_OBJECTS)),
        ("COUNT", count_entry, keyed(TWO_OBJECTS)),
        ("COUNT-IF", count_if_entry, keyed(TWO_OBJECTS)),
        ("COUNT-IF-NOT", count_if_not_entry, keyed(TWO_OBJECTS)),
        ("SEARCH", search_entry, keyed(TWO_OBJECTS)),
        ("MISMATCH", mismatch_entry, keyed(TWO_OBJECTS)),
        ("MAPCAR", mapcar_entry, spread(TWO_OBJECTS)),
        ("MAPC", mapc_entry, spread(TWO_OBJECTS)),
        ("MAPLIST", maplist_entry, spread(TWO_OBJECTS)),
        ("MAPL", mapl_entry, spread(TWO_OBJECTS)),
        ("MAPCAN", mapcan_entry, spread(TWO_OBJECTS)),
        ("MAPCON", mapcon_entry, spread(TWO_OBJECTS)),
        ("MAP", map_entry, spread(THREE_OBJECTS)),
        ("MAP-INTO", map_into_entry, spread(TWO_OBJECTS)),
        ("REDUCE", reduce_entry, keyed(TWO_OBJECTS)),
        ("EVERY", every_entry, spread(TWO_OBJECTS)),
        ("SOME", some_entry, spread(TWO_OBJECTS)),
        ("NOTANY", notany_entry, spread(TWO_OBJECTS)),
        ("NOTEVERY", notevery_entry, spread(TWO_OBJECTS)),
        ("REMOVE", remove_entry, keyed(TWO_OBJECTS)),
        (
            "REMOVE-DUPLICATES",
            remove_duplicates_entry,
            keyed(ONE_OBJECT),
        ),
        ("REMOVE-IF", remove_if_entry, keyed(TWO_OBJECTS)),
        ("REMOVE-IF-NOT", remove_if_not_entry, keyed(TWO_OBJECTS)),
        ("DELETE", remove_entry, keyed(TWO_OBJECTS)),
        (
            "DELETE-DUPLICATES",
            remove_duplicates_entry,
            keyed(ONE_OBJECT),
        ),
        ("DELETE-IF", remove_if_entry, keyed(TWO_OBJECTS)),
        ("DELETE-IF-NOT", remove_if_not_entry, keyed(TWO_OBJECTS)),
        ("SUBSTITUTE", substitute_entry, keyed(THREE_OBJECTS)),
        ("SUBSTITUTE-IF", substitute_if_entry, keyed(THREE_OBJECTS)),
        (
            "SUBSTITUTE-IF-NOT",
            substitute_if_not_entry,
            keyed(THREE_OBJECTS),
        ),
        ("NSUBSTITUTE", nsubstitute_entry, keyed(THREE_OBJECTS)),
        ("NSUBSTITUTE-IF", nsubstitute_if_entry, keyed(THREE_OBJECTS)),
        (
            "NSUBSTITUTE-IF-NOT",
            nsubstitute_if_not_entry,
            keyed(THREE_OBJECTS),
        ),
        ("SUBST", subst_entry, keyed(THREE_OBJECTS)),
        ("SUBST-IF", subst_if_entry, keyed(THREE_OBJECTS)),
        ("SUBST-IF-NOT", subst_if_not_entry, keyed(THREE_OBJECTS)),
        ("NSUBST", nsubst_entry, keyed(THREE_OBJECTS)),
        ("NSUBST-IF", nsubst_if_entry, keyed(THREE_OBJECTS)),
        ("NSUBST-IF-NOT", nsubst_if_not_entry, keyed(THREE_OBJECTS)),
        ("SUBLIS", sublis_entry, keyed(TWO_OBJECTS)),
        ("NSUBLIS", nsublis_entry, keyed(TWO_OBJECTS)),
        ("SORT", sort_entry, keyed(TWO_OBJECTS)),
        ("STABLE-SORT", stable_sort_entry, keyed(TWO_OBJECTS)),
        ("MERGE", merge_entry, keyed(FOUR_OBJECTS)),
        ("UNION", union_entry, keyed(TWO_OBJECTS)),
        ("INTERSECTION", intersection_entry, keyed(TWO_OBJECTS)),
        ("SET-DIFFERENCE", set_difference_entry, keyed(TWO_OBJECTS)),
        (
            "SET-EXCLUSIVE-OR",
            set_exclusive_or_entry,
            keyed(TWO_OBJECTS),
        ),
        ("SUBSETP", subsetp_entry, keyed(TWO_OBJECTS)),
        ("ADJOIN", adjoin_entry, keyed(TWO_OBJECTS)),
        ("ASSOC", assoc_entry, keyed(TWO_OBJECTS)),
        ("RASSOC", rassoc_entry, keyed(TWO_OBJECTS)),
        ("MEMBER", member_entry, keyed(TWO_OBJECTS)),
    ] {
        register_adapted(runtime, ctx, name, descriptor, function)?;
    }
    Ok(())
}
