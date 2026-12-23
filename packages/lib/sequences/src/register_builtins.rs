use super::{
    DESTINATION_TYPE, INDEX, LIST, OBJECT, ONE_OBJECT, Parameter, REST, SEQUENCE, TWO_OBJECTS,
    append_builtin, atom_builtin, car_builtin, cdr_builtin, concatenate_builtin, cons_builtin,
    cons_p_builtin, copy_list_builtin, copy_seq_builtin, copy_tree_builtin, direct_descriptor,
    domain, eighth_builtin, elt_builtin, endp_builtin, equal_builtin, equalp_builtin,
    fifth_builtin, first_builtin, fourth_builtin, ldiff_builtin, length_builtin, list_builtin,
    list_length_builtin, list_p_builtin, list_star_builtin, nconc_builtin, ninth_builtin,
    nreconc_builtin, nreverse_builtin, nth_builtin, nthcdr_builtin, register_adapted,
    register_direct, rest_builtin, revappend_builtin, reverse_builtin, rplaca_builtin,
    rplacd_builtin, second_builtin, seventh_builtin, sixth_builtin, subseq_builtin, tailp_builtin,
    tenth_builtin, third_builtin,
};
use ncl_object::{
    Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FromLispArg, LambdaList, LispError, List, ObjectError, Runtime, ThreadContext,
};

#[path = "register_builtins_associations.rs"]
mod associations;
#[path = "register_builtins_last_butlast.rs"]
mod last_butlast;
#[path = "register_make_list.rs"]
mod make_list;
#[path = "register_builtins_predicates.rs"]
mod predicates;
#[path = "register_builtins_variadic.rs"]
mod variadic;

const LIST_PARAMETERS: &[Parameter] = &[LIST];
const LIST_AND_OBJECT: &[Parameter] = &[LIST, OBJECT];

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
    reason = "the entry point keeps the fixed and specialized builtin registrations together"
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
    associations::register(runtime, &mut ctx)?;
    predicates::register(runtime, &mut ctx)?;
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
    variadic::register(runtime, &mut ctx)?;
    Ok(())
}
const fn ctx_ref(ctx: &mut ThreadContext) -> &mut ThreadContext {
    ctx
}
