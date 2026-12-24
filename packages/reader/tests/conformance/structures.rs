//! `#S` slot names and values.

use ncl_object::{HeapRootedWord, Word, make_simple_vector, structure_ref};
use ncl_reader::ReadError;

use crate::support::Lisp;

/// Register a structure class `POINT` with the slots `X` and `Y`.
fn point(lisp: &mut Lisp) {
    lisp.ctx.set_gc_stress(false);
    let name = lisp.symbol("COMMON-LISP-USER", "POINT");
    let mut descriptors = Vec::new();
    for slot in ["X", "Y"] {
        let slot = lisp.symbol("COMMON-LISP-USER", slot);
        let descriptor = [slot.get(), Word::NIL, Word::NIL];
        let descriptor = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &descriptor).unwrap();
        descriptors.push(lisp.root(descriptor));
    }
    let words = descriptors
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    let slots = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &words).unwrap();
    let slots = lisp.root(slots);
    let class = [
        name.get(),
        Word::NIL,
        slots.get(),
        Word::fixnum(2),
        slots.get(),
    ];
    let class = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &class).unwrap();
    let layout = lisp.runtime.register_structure_layout(2).unwrap();
    lisp.runtime
        .register_structure_class_with_parent(&mut lisp.ctx, layout, None, name.get(), class)
        .unwrap();
    lisp.ctx.set_gc_stress(true);
}

#[test]
fn slot_names_are_string_designators() {
    let mut lisp = Lisp::new();
    point(&mut lisp);
    for text in [
        "#s(point :x 1 :y 2)",
        "#S(point x 1 y 2)",
        "#s(point \"X\" 1 \"Y\" 2)",
        "#s(point #\\X 1 #\\Y 2)",
        "#s(point #:y 2 :x 1)",
        "#s(point :x 1 :y 2 :x 3)",
        "#s(point :x 1 :y 2 :allow-other-keys common-lisp:nil)",
        "#s(point :x 1 :z 4 :y 2 :allow-other-keys t)",
        "#s(point :allow-other-keys t :z 4 :allow-other-keys common-lisp:nil :x 1 :y 2)",
    ] {
        let structure = lisp
            .read(text)
            .unwrap_or_else(|error| panic!("{text}: {error}"));
        for (slot, value) in [(0, 1), (1, 2)] {
            assert_eq!(
                structure_ref(&lisp.ctx, structure.get(), slot),
                Ok(Word::fixnum(value)),
                "{text}"
            );
        }
    }
}

#[test]
fn malformed_structures_are_errors() {
    let mut lisp = Lisp::new();
    point(&mut lisp);
    for text in [
        "#s",
        "#s x",
        "#s()",
        "#s(point . x)",
        "#s(1 :x 1)",
        "#s(nowhere :x 1)",
        "#s(point :x)",
        "#s(point 1 2)",
        "#s(point (x) 2)",
        "#s(point :z 1)",
        "#s(point :z 1 :allow-other-keys common-lisp:nil)",
        "#s(point :allow-other-keys common-lisp:nil :z 1 :allow-other-keys t)",
    ] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::StructureSyntax),
            "{text}"
        );
    }
}

#[test]
fn a_structure_may_contain_itself() {
    let mut lisp = Lisp::new();
    point(&mut lisp);
    let structure = lisp.read("#1=#s(point :x #1# :y (#1#))").unwrap();
    assert_eq!(
        structure_ref(&lisp.ctx, structure.get(), 0),
        Ok(structure.get())
    );
    let nested = structure_ref(&lisp.ctx, structure.get(), 1).unwrap();
    assert_eq!(ncl_object::car(&lisp.ctx, nested), Ok(structure.get()));
}
