use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, car, cdr};

use crate::setf::{expand_get_setf_expansion, expand_incf, expand_rotatef};
use crate::{PlaceRegistry, SetfExpansion, list, symbol};

/// A place form: a symbol by name, or a list.
enum Form {
    Name(&'static str),
    List(Vec<Self>),
}

use Form::{List, Name};

fn build(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: &Form,
) -> Result<HeapRootedWord, ObjectError> {
    let word = match form {
        Name(name) => symbol(ctx, runtime, name)?,
        List(parts) => {
            let parts = parts
                .iter()
                .map(|part| build(ctx, runtime, part))
                .collect::<Result<Vec<_>, _>>()?;
            let parts = parts.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
            list(ctx, runtime, &parts)?
        }
    };
    HeapRootedWord::new(ctx, word)
}

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);
    Ok((runtime, ctx))
}

/// Expand `place` while every allocation collects and only registered roots
/// keep an object alive.
fn expand_under_precise_gc(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    place: &Form,
) -> Result<SetfExpansion, ObjectError> {
    let place = build(ctx, runtime, place)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);
    let registry = PlaceRegistry::new(runtime);
    let expansion = expand_get_setf_expansion(ctx, runtime, &registry, place.get());
    ctx.set_gc_stress(false);
    expansion
}

/// Whether `form` is, or contains in car or cdr position, `wanted`.
fn mentions(ctx: &ThreadContext, form: Word, wanted: Word) -> Result<bool, ObjectError> {
    Ok(form == wanted
        || (form.is_cons()
            && (mentions(ctx, car(ctx, form)?, wanted)?
                || mentions(ctx, cdr(ctx, form)?, wanted)?)))
}

fn nested_places() -> Vec<(Form, Vec<&'static str>, usize)> {
    let car_of = |name| List(vec![Name("CAR"), Name(name)]);
    let quoted = |name| List(vec![Name("FUNCTION"), Name(name)]);
    vec![
        (
            List(vec![Name("LDB"), Name("N3-BYTE"), car_of("N3-A")]),
            vec!["N3-BYTE", "N3-A"],
            1,
        ),
        (
            List(vec![Name("MASK-FIELD"), Name("N3-BYTE"), car_of("N3-A")]),
            vec!["N3-BYTE", "N3-A"],
            1,
        ),
        (
            List(vec![Name("GETF"), car_of("N3-A"), Name("N3-KEY")]),
            vec!["N3-A", "N3-KEY"],
            1,
        ),
        (
            List(vec![Name("VALUES"), car_of("N3-A"), car_of("N3-B")]),
            vec!["N3-A", "N3-B"],
            2,
        ),
        (
            List(vec![
                Name("APPLY"),
                quoted("AREF"),
                Name("N3-A"),
                Name("N3-B"),
            ]),
            vec!["N3-A", "N3-B"],
            1,
        ),
    ]
}

#[test]
fn nested_places_bind_every_subform_once_in_order() -> Result<(), ObjectError> {
    for (place, subforms, store_count) in nested_places() {
        let (runtime, mut ctx) = fixture()?;
        let expansion = expand_under_precise_gc(&mut ctx, &runtime, &place)?;
        let mut expected = Vec::new();
        for name in subforms {
            expected.push(symbol(&mut ctx, &runtime, name)?);
        }
        assert_eq!(expansion.value_forms, expected);
        assert_eq!(expansion.temporary_variables.len(), expected.len());
        assert_eq!(expansion.store_variables.len(), store_count);

        let mut variables = expansion.temporary_variables.clone();
        variables.extend(&expansion.store_variables);
        for (index, variable) in variables.iter().enumerate() {
            ncl_object::symbol_name(&ctx, *variable)?;
            assert!(!variables[index + 1..].contains(variable));
            assert!(mentions(&ctx, expansion.store_form, *variable)?);
        }
        for temporary in &expansion.temporary_variables {
            assert!(mentions(&ctx, expansion.access_form, *temporary)?);
        }
        for subform in expected {
            assert!(!mentions(&ctx, expansion.store_form, subform)?);
            assert!(!mentions(&ctx, expansion.access_form, subform)?);
        }
    }
    Ok(())
}

#[test]
fn values_place_without_places_has_no_store_variable() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let expansion = expand_under_precise_gc(&mut ctx, &runtime, &List(vec![Name("VALUES")]))?;
    assert!(expansion.temporary_variables.is_empty());
    assert!(expansion.store_variables.is_empty());
    Ok(())
}

#[test]
fn a_nested_place_uses_up_the_expansion_limit() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let parts = [
        build(&mut ctx, &runtime, &Name("VALUES"))?,
        build(&mut ctx, &runtime, &Name("N3-A"))?,
    ];
    let registry = PlaceRegistry::new(&runtime);
    assert!(super::nested_place(&mut ctx, &runtime, registry, &parts, 1)?.is_some());
    assert!(matches!(
        super::nested_place(&mut ctx, &runtime, registry, &parts, 0),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn only_operators_that_move_values_accept_several_store_variables() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let place = List(vec![Name("VALUES"), Name("N3-A"), Name("N3-B")]);
    let place = build(&mut ctx, &runtime, &place)?;
    let registry = PlaceRegistry::new(&runtime);
    assert!(matches!(
        expand_incf(&mut ctx, &runtime, &registry, &[place.get()]),
        Err(ObjectError::TypeError)
    ));
    let rotated = expand_rotatef(&mut ctx, &runtime, &registry, &[place.get(), place.get()])?;
    let keep = symbol(&mut ctx, &runtime, "MULTIPLE-VALUE-LIST")?;
    assert!(mentions(&ctx, rotated, keep)?);
    Ok(())
}
