use super::register_extra::{
    adjoin_entry, assoc_entry, every_entry, intersection_entry, map_entry, map_into_entry,
    mapc_entry, mapcan_entry, mapcar_entry, mapcon_entry, mapl_entry, maplist_entry, member_entry,
    notany_entry, notevery_entry, nsublis_entry, nsubst_entry, nsubst_if_entry,
    nsubst_if_not_entry, rassoc_entry, reduce_entry, remove_duplicates_entry, remove_entry,
    remove_if_entry, remove_if_not_entry, set_difference_entry, set_exclusive_or_entry, some_entry,
    sort_entry, stable_sort_entry, sublis_entry, subsetp_entry, subst_entry, subst_if_entry,
    subst_if_not_entry, substitute_entry, substitute_if_entry, substitute_if_not_entry,
    union_entry,
};
use super::{
    DESTINATION_TYPE, INDEX, LIST, OBJECT, ONE_OBJECT, Parameter, REST, SEQUENCE, TWO_OBJECTS,
    acons_builtin, append_builtin, atom_builtin, car_builtin, cdr_builtin, concatenate_builtin,
    cons_builtin, cons_p_builtin, copy_alist_builtin, copy_list_builtin, copy_seq_builtin,
    copy_tree_builtin, count_entry, count_if_entry, count_if_not_entry, direct_descriptor, domain,
    eighth_builtin, elt_builtin, endp_builtin, equal_builtin, equalp_builtin, fifth_builtin,
    find_entry, find_if_entry, find_if_not_entry, first_builtin, fourth_builtin, getf_builtin,
    ldiff_builtin, length_builtin, list_builtin, list_length_builtin, list_p_builtin,
    list_star_builtin, mismatch_entry, nconc_builtin, ninth_builtin, nreconc_builtin,
    nreverse_builtin, nth_builtin, nthcdr_builtin, position_entry, position_if_entry,
    position_if_not_entry, register_adapted, register_direct, rest_builtin, revappend_builtin,
    reverse_builtin, rplaca_builtin, rplacd_builtin, search_entry, second_builtin, seventh_builtin,
    sixth_builtin, subseq_builtin, tailp_builtin, tenth_builtin, third_builtin,
};
use ncl_object::{
    Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FromLispArg, LambdaList, LispError, List, ObjectError, Runtime, ThreadContext,
};

#[path = "register_builtins_last_butlast.rs"]
mod last_butlast;
#[path = "register_make_list.rs"]
mod make_list;

const LIST_PARAMETERS: &[Parameter] = &[LIST];
const LIST_AND_OBJECT: &[Parameter] = &[LIST, OBJECT];
const THREE_OBJECTS: &[Parameter] = &[OBJECT, OBJECT, OBJECT];

macro_rules! composed_list_accessor {
    ($name:ident, $($accessor:path),+ $(,)?) => {
        fn $name(ctx: &ThreadContext, runtime: &Runtime, mut value: List) -> Result<ncl_object::Word, LispError> {
            composed_list_accessor!(@apply ctx, runtime, value, $($accessor),+)
        }
    };
    (@apply $ctx:ident, $runtime:ident, $value:ident, $accessor:path) => {
        $accessor($ctx, $runtime, $value)
    };
    (@apply $ctx:ident, $runtime:ident, $value:ident, $accessor:path, $($rest:path),+ $(,)?) => {{
        let next = $accessor($ctx, $runtime, $value)?;
        $value = List::from_lisp_arg($ctx, next)?;
        composed_list_accessor!(@apply $ctx, $runtime, $value, $($rest),+)
    }};
}

macro_rules! define_composed_builtin {
    ($name:ident, $implementation:ident, $($accessor:path),+ $(,)?) => {
        composed_list_accessor!($implementation, $($accessor),+);
        ncl_object::typed_builtin!($name, $implementation, (value: List));
    };
}

define_composed_builtin!(
    caar_builtin,
    caar_implementation,
    domain::list::car,
    domain::list::car
);
fn cadr_implementation(
    ctx: &ThreadContext,
    runtime: &Runtime,
    value: List,
) -> Result<ncl_object::Word, LispError> {
    let value = domain::list::cdr(ctx, runtime, value)?;
    let value = List::from_lisp_arg(ctx, value)?;
    domain::list::car(ctx, runtime, value)
}
ncl_object::typed_builtin!(cadr_builtin, cadr_implementation, (value: List));
define_composed_builtin!(
    cdar_builtin,
    cdar_implementation,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cddr_builtin,
    cddr_implementation,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    caaar_builtin,
    caaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    caadr_builtin,
    caadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    cadar_builtin,
    cadar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    caddr_builtin,
    caddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    cdaar_builtin,
    cdaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cdadr_builtin,
    cdadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cddar_builtin,
    cddar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    cdddr_builtin,
    cdddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    caaaar_builtin,
    caaaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    caaadr_builtin,
    caaadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    caadar_builtin,
    caadar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    caaddr_builtin,
    caaddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::car,
    domain::list::car
);
define_composed_builtin!(
    cadaar_builtin,
    cadaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    cadadr_builtin,
    cadadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    caddar_builtin,
    caddar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    cadddr_builtin,
    cadddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::car
);
define_composed_builtin!(
    cdaaar_builtin,
    cdaaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cdaadr_builtin,
    cdaadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cdadar_builtin,
    cdadar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cdaddr_builtin,
    cdaddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::car,
    domain::list::cdr
);
define_composed_builtin!(
    cddaar_builtin,
    cddaar_implementation,
    domain::list::car,
    domain::list::car,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    cddadr_builtin,
    cddadr_implementation,
    domain::list::cdr,
    domain::list::car,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    cdddar_builtin,
    cdddar_implementation,
    domain::list::car,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::cdr
);
define_composed_builtin!(
    cddddr_builtin,
    cddddr_implementation,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::cdr,
    domain::list::cdr
);

#[expect(
    clippy::too_many_lines,
    reason = "the entry point keeps direct, adapted, and variadic builtin registrations together"
)]
/// Register the implemented list and sequence builtins.
///
/// # Errors
///
/// Returns an object error when a builtin cannot be registered.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    for (name, function, required) in [
        ("ATOM", atom_builtin as ncl_object::RustBuiltin, ONE_OBJECT),
        ("ACONS", acons_builtin, THREE_OBJECTS),
        ("CONSP", cons_p_builtin, ONE_OBJECT),
        ("LISTP", list_p_builtin, ONE_OBJECT),
        ("ENDP", endp_builtin, ONE_OBJECT),
        ("TAILP", tailp_builtin, TWO_OBJECTS),
        ("LDIFF", ldiff_builtin, LIST_AND_OBJECT),
        ("REVAPPEND", revappend_builtin, LIST_AND_OBJECT),
        ("NRECONC", nreconc_builtin, LIST_AND_OBJECT),
        ("CAR", car_builtin, LIST_PARAMETERS),
        ("CDR", cdr_builtin, LIST_PARAMETERS),
        ("REST", rest_builtin, LIST_PARAMETERS),
        ("CONS", cons_builtin, TWO_OBJECTS),
        ("RPLACA", rplaca_builtin, TWO_OBJECTS),
        ("RPLACD", rplacd_builtin, TWO_OBJECTS),
        ("COPY-LIST", copy_list_builtin, LIST_PARAMETERS),
        ("COPY-ALIST", copy_alist_builtin, LIST_PARAMETERS),
        ("COPY-TREE", copy_tree_builtin, ONE_OBJECT),
        ("EQUAL", equal_builtin, TWO_OBJECTS),
        ("EQUALP", equalp_builtin, TWO_OBJECTS),
        ("NTH", nth_builtin, &[INDEX, LIST][..]), // check-added-lines: allow(index) slice type
        ("NTHCDR", nthcdr_builtin, &[INDEX, LIST][..]), // check-added-lines: allow(index) slice type
        ("LIST-LENGTH", list_length_builtin, LIST_PARAMETERS),
        ("FIRST", first_builtin, LIST_PARAMETERS),
        ("SECOND", second_builtin, LIST_PARAMETERS),
        ("THIRD", third_builtin, LIST_PARAMETERS),
        ("FOURTH", fourth_builtin, LIST_PARAMETERS),
        ("FIFTH", fifth_builtin, LIST_PARAMETERS),
        ("SIXTH", sixth_builtin, LIST_PARAMETERS),
        ("SEVENTH", seventh_builtin, LIST_PARAMETERS),
        ("EIGHTH", eighth_builtin, LIST_PARAMETERS),
        ("NINTH", ninth_builtin, LIST_PARAMETERS),
        ("TENTH", tenth_builtin, LIST_PARAMETERS),
        ("CAAR", caar_builtin, LIST_PARAMETERS),
        ("CADR", cadr_builtin, LIST_PARAMETERS),
        ("CDAR", cdar_builtin, LIST_PARAMETERS),
        ("CDDR", cddr_builtin, LIST_PARAMETERS),
        ("CAAAR", caaar_builtin, LIST_PARAMETERS),
        ("CAADR", caadr_builtin, LIST_PARAMETERS),
        ("CADAR", cadar_builtin, LIST_PARAMETERS),
        ("CADDR", caddr_builtin, LIST_PARAMETERS),
        ("CDAAR", cdaar_builtin, LIST_PARAMETERS),
        ("CDADR", cdadr_builtin, LIST_PARAMETERS),
        ("CDDAR", cddar_builtin, LIST_PARAMETERS),
        ("CDDDR", cdddr_builtin, LIST_PARAMETERS),
        ("CAAAAR", caaaar_builtin, LIST_PARAMETERS),
        ("CAAADR", caaadr_builtin, LIST_PARAMETERS),
        ("CAADAR", caadar_builtin, LIST_PARAMETERS),
        ("CAADDR", caaddr_builtin, LIST_PARAMETERS),
        ("CADAAR", cadaar_builtin, LIST_PARAMETERS),
        ("CADADR", cadadr_builtin, LIST_PARAMETERS),
        ("CADDAR", caddar_builtin, LIST_PARAMETERS),
        ("CADDDR", cadddr_builtin, LIST_PARAMETERS),
        ("CDAAAR", cdaaar_builtin, LIST_PARAMETERS),
        ("CDAADR", cdaadr_builtin, LIST_PARAMETERS),
        ("CDADAR", cdadar_builtin, LIST_PARAMETERS),
        ("CDADDR", cdaddr_builtin, LIST_PARAMETERS),
        ("CDDAAR", cddaar_builtin, LIST_PARAMETERS),
        ("CDDADR", cddadr_builtin, LIST_PARAMETERS),
        ("CDDDAR", cdddar_builtin, LIST_PARAMETERS),
        ("CDDDDR", cddddr_builtin, LIST_PARAMETERS),
    ] {
        runtime.register_builtin(
            ctx_ref(&mut ctx),
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(direct_descriptor(required), function),
        )?;
    }
    let rest = Builtin {
        lambda_list: LambdaList::with_rest(&[], REST),
        convention: BuiltinConvention::Adapted,
    };
    for (name, function, descriptor) in [
        ("LIST", list_builtin as ncl_object::RustBuiltin, rest),
        ("APPEND", append_builtin, rest),
        ("NCONC", nconc_builtin, rest),
        ("MAKE-LIST", make_list::make_list, make_list::DESCRIPTOR),
    ] {
        register_adapted(runtime, &mut ctx, name, descriptor, function)?;
    }
    register_adapted(
        runtime,
        &mut ctx,
        "LIST*",
        Builtin {
            lambda_list: LambdaList::with_rest(ONE_OBJECT, REST),
            convention: BuiltinConvention::Adapted,
        },
        list_star_builtin,
    )?;
    register_adapted(
        runtime,
        &mut ctx,
        "CONCATENATE",
        Builtin {
            lambda_list: LambdaList::with_rest(&[DESTINATION_TYPE], REST),
            convention: BuiltinConvention::Adapted,
        },
        concatenate_builtin,
    )?;
    for (name, function, params) in [
        (
            "LENGTH",
            length_builtin as ncl_object::RustBuiltin,
            &[SEQUENCE][..], // check-added-lines: allow(index) slice type
        ),
        ("REVERSE", reverse_builtin, &[SEQUENCE][..]), // check-added-lines: allow(index) slice type
        ("NREVERSE", nreverse_builtin, &[SEQUENCE][..]), // check-added-lines: allow(index) slice type
        ("ELT", elt_builtin, &[SEQUENCE, INDEX][..]), // check-added-lines: allow(index) slice type
    ] {
        register_direct(runtime, &mut ctx, name, direct_descriptor(params), function)?;
    }
    register_direct(
        runtime,
        &mut ctx,
        "COPY-SEQ",
        direct_descriptor(&[OBJECT]),
        copy_seq_builtin,
    )?;
    register_adapted(
        runtime,
        &mut ctx,
        "SUBSEQ",
        Builtin {
            lambda_list: LambdaList::with_optional(&[SEQUENCE, INDEX], &[INDEX]),
            convention: BuiltinConvention::Adapted,
        },
        subseq_builtin,
    )?;
    last_butlast::register(runtime, &mut ctx)?;
    register_adapted(
        runtime,
        &mut ctx,
        "GETF",
        Builtin {
            lambda_list: LambdaList::with_optional(TWO_OBJECTS, ONE_OBJECT),
            convention: BuiltinConvention::Adapted,
        },
        getf_builtin,
    )?;
    for (name, implementation) in [
        ("FILL", domain::filter::fill_implementation()),
        ("REPLACE", domain::filter::replace_implementation()),
    ] {
        runtime.register_builtin(
            ctx_ref(&mut ctx),
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation,
        )?;
    }
    let variadic = Builtin {
        lambda_list: LambdaList::with_rest(&[], REST),
        convention: BuiltinConvention::Adapted,
    };
    for (name, function) in [
        ("FIND", find_entry as ncl_object::RustBuiltin),
        ("FIND-IF", find_if_entry),
        ("FIND-IF-NOT", find_if_not_entry),
        ("POSITION", position_entry),
        ("POSITION-IF", position_if_entry),
        ("POSITION-IF-NOT", position_if_not_entry),
        ("COUNT", count_entry),
        ("COUNT-IF", count_if_entry),
        ("COUNT-IF-NOT", count_if_not_entry),
        ("SEARCH", search_entry),
        ("MISMATCH", mismatch_entry),
        ("MAPCAR", mapcar_entry),
        ("MAPC", mapc_entry),
        ("MAPLIST", maplist_entry),
        ("MAPL", mapl_entry),
        ("MAPCAN", mapcan_entry),
        ("MAPCON", mapcon_entry),
        ("MAP", map_entry),
        ("MAP-INTO", map_into_entry),
        ("REDUCE", reduce_entry),
        ("EVERY", every_entry),
        ("SOME", some_entry),
        ("NOTANY", notany_entry),
        ("NOTEVERY", notevery_entry),
        ("REMOVE", remove_entry),
        ("REMOVE-DUPLICATES", remove_duplicates_entry),
        ("REMOVE-IF", remove_if_entry),
        ("REMOVE-IF-NOT", remove_if_not_entry),
        ("DELETE", remove_entry),
        ("DELETE-IF", remove_if_entry),
        ("DELETE-IF-NOT", remove_if_not_entry),
        ("SUBSTITUTE", substitute_entry),
        ("SUBSTITUTE-IF", substitute_if_entry),
        ("SUBSTITUTE-IF-NOT", substitute_if_not_entry),
        ("SUBST", subst_entry),
        ("SUBST-IF", subst_if_entry),
        ("SUBST-IF-NOT", subst_if_not_entry),
        ("NSUBST", nsubst_entry),
        ("NSUBST-IF", nsubst_if_entry),
        ("NSUBST-IF-NOT", nsubst_if_not_entry),
        ("SUBLIS", sublis_entry),
        ("NSUBLIS", nsublis_entry),
        ("NSUBSTITUTE", substitute_entry),
        ("NSUBSTITUTE-IF", substitute_if_entry),
        ("NSUBSTITUTE-IF-NOT", substitute_if_not_entry),
        ("SORT", sort_entry),
        ("STABLE-SORT", stable_sort_entry),
        ("UNION", union_entry),
        ("INTERSECTION", intersection_entry),
        ("SET-DIFFERENCE", set_difference_entry),
        ("SET-EXCLUSIVE-OR", set_exclusive_or_entry),
        ("SUBSETP", subsetp_entry),
        ("ADJOIN", adjoin_entry),
        ("ASSOC", assoc_entry),
        ("RASSOC", rassoc_entry),
        ("MEMBER", member_entry),
    ] {
        register_adapted(runtime, &mut ctx, name, variadic, function)?;
    }
    Ok(())
}
const fn ctx_ref(ctx: &mut ThreadContext) -> &mut ThreadContext {
    ctx
}
