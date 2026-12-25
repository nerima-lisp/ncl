//! Literals with a part the literal set cannot represent, and literals whose
//! object is malformed. Neither may be converted to something else.

use ncl_arrays::{ArrayElementType, ArrayOptions, make_array};
use ncl_compiler_front::form::{UninternedTable, list, literal, symbol_ref};
use ncl_compiler_front::{FrontError, Literal};
use ncl_object::{
    ObjectError, Runtime, StorageCondition, ThreadContext, Word, array_offset,
    make_bignum_from_i128, make_complex, make_cons, make_instance, make_ratio,
    make_specialized_array, make_string, make_symbol, make_value_cell, number_offset, put,
    specialized_array_offset, string_offset,
};

struct Forms {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Forms {
    fn new() -> Self {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("context: {error:?}"));
        Self { runtime, ctx }
    }

    fn make<T>(
        &mut self,
        make: impl FnOnce(&mut ThreadContext, &Runtime) -> Result<T, ObjectError>,
    ) -> T {
        make(&mut self.ctx, &self.runtime).unwrap_or_else(|error| panic!("object: {error:?}"))
    }

    /// An object the literal set cannot represent.
    fn cell(&mut self) -> Word {
        self.make(|ctx, runtime| make_value_cell(ctx, runtime, Word::NIL))
    }

    /// Overwrite one slot of `object` with `NIL`, which no slot used here holds.
    fn break_slot(&mut self, object: Word, slot: usize) {
        put(&mut self.ctx, object, slot, Word::NIL)
            .unwrap_or_else(|error| panic!("slot {slot}: {error:?}"));
    }

    fn literal(&mut self, word: Word) -> Result<Literal, FrontError> {
        let mut table = UninternedTable::new(&mut self.ctx);
        literal(&mut self.ctx, &self.runtime, &mut table, word)
    }
}

#[test]
fn an_unregistered_thread_cannot_read_a_cons() {
    let mut forms = Forms::new();
    let cons = forms.make(|ctx, runtime| make_cons(ctx, runtime, Word::fixnum(1), Word::NIL));
    let mut stranger = ThreadContext::new();
    let mut table = UninternedTable::new(&mut stranger);
    let unregistered =
        FrontError::Object(ObjectError::Storage(StorageCondition::ThreadNotRegistered));
    assert_eq!(
        literal(&mut stranger, &forms.runtime, &mut table, cons),
        Err(unregistered.clone())
    );
    assert_eq!(list(&mut stranger, cons), Err(unregistered));
    assert_eq!(list(&mut forms.ctx, cons), Ok(vec![Word::fixnum(1)]));
}

#[test]
fn an_unsupported_object_is_rejected_in_either_half_of_a_cons() {
    let mut forms = Forms::new();
    let cell = forms.cell();
    let head = forms.make(|ctx, runtime| make_cons(ctx, runtime, cell, Word::NIL));
    assert_eq!(forms.literal(head), Err(FrontError::UnsupportedLiteral));
    let cell = forms.cell();
    let tail = forms.make(|ctx, runtime| make_cons(ctx, runtime, Word::NIL, cell));
    assert_eq!(forms.literal(tail), Err(FrontError::UnsupportedLiteral));
}

#[test]
fn an_unsupported_object_is_rejected_in_a_specialized_array() {
    let mut forms = Forms::new();
    let cell = forms.cell();
    let array = forms.make(|ctx, runtime| {
        make_specialized_array(ctx, runtime, ArrayElementType::SingleFloat, &[cell])
    });
    assert_eq!(forms.literal(array), Err(FrontError::UnsupportedLiteral));
}

#[test]
fn an_instance_of_a_class_other_than_pathname_is_rejected() {
    let mut forms = Forms::new();
    forms.make(|ctx, runtime| runtime.define_class(ctx, "PATHNAME", Word::fixnum(9)));
    let instance =
        forms.make(|ctx, runtime| make_instance(ctx, runtime, Word::fixnum(8), &[Word::NIL]));
    assert_eq!(
        forms.literal(instance.as_word()),
        Err(FrontError::UnsupportedLiteral)
    );
}

#[test]
fn a_number_with_a_part_that_is_no_number_is_rejected() {
    let mut forms = Forms::new();
    let one = Word::fixnum(1);
    for swapped in [false, true] {
        let cell = forms.cell();
        let (first, second) = if swapped { (one, cell) } else { (cell, one) };
        let ratio: Word =
            forms.make(|ctx, runtime| make_ratio(ctx, runtime, first, second).map(Word::from));
        assert_eq!(
            forms.literal(ratio),
            Err(FrontError::UnsupportedLiteral),
            "ratio, swapped: {swapped}"
        );
        let cell = forms.cell();
        let (first, second) = if swapped { (one, cell) } else { (cell, one) };
        let complex: Word =
            forms.make(|ctx, runtime| make_complex(ctx, runtime, first, second).map(Word::from));
        assert_eq!(
            forms.literal(complex),
            Err(FrontError::UnsupportedLiteral),
            "complex, swapped: {swapped}"
        );
    }
}

#[test]
fn a_bignum_without_a_limb_count_is_malformed() {
    let mut forms = Forms::new();
    let bignum: Word = forms
        .make(|ctx, runtime| make_bignum_from_i128(ctx, runtime, 1_i128 << 80).map(Word::from));
    assert!(matches!(forms.literal(bignum), Ok(Literal::Number(_))));
    forms.break_slot(bignum, number_offset::LIMB_COUNT);
    assert_eq!(
        forms.literal(bignum),
        Err(FrontError::Object(ObjectError::Layout))
    );
}

#[test]
fn a_string_with_a_malformed_slot_is_rejected() {
    for slot in [string_offset::LENGTH, string_offset::DATA] {
        let mut forms = Forms::new();
        let string = forms.make(|ctx, runtime| make_string(ctx, runtime, &['a']));
        let symbol = forms.make(|ctx, runtime| make_symbol(ctx, runtime, string));
        assert!(forms.literal(string).is_ok(), "slot {slot}");
        assert!(forms.literal(symbol).is_ok(), "slot {slot}");
        forms.break_slot(string, slot);
        for word in [string, symbol] {
            assert_eq!(
                forms.literal(word),
                Err(FrontError::Object(ObjectError::Layout)),
                "slot {slot}"
            );
        }
    }
}

#[test]
fn an_object_that_is_no_symbol_has_no_symbol_reference() {
    let mut forms = Forms::new();
    let mut table = UninternedTable::new(&mut forms.ctx);
    assert_eq!(
        symbol_ref(&mut forms.ctx, &mut table, Word::fixnum(1)),
        Err(FrontError::Object(ObjectError::TypeError))
    );
}

#[test]
fn a_general_array_with_a_malformed_slot_is_rejected() {
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::NIL,
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    for slot in [array_offset::DYNAMIC_BASE, array_offset::ELEMENT_TYPE] {
        let mut forms = Forms::new();
        let array = forms.make(|ctx, runtime| make_array(ctx, runtime, &[1, 1], options));
        assert!(forms.literal(array).is_ok(), "slot {slot}");
        forms.break_slot(array, slot);
        assert_eq!(
            forms.literal(array),
            Err(FrontError::Object(ObjectError::Layout)),
            "slot {slot}"
        );
    }
}

#[test]
fn a_specialized_array_with_a_malformed_slot_is_rejected() {
    for slot in [
        specialized_array_offset::ELEMENT_TYPE,
        specialized_array_offset::LENGTH,
    ] {
        let mut forms = Forms::new();
        let array = forms.make(|ctx, runtime| {
            make_specialized_array(ctx, runtime, ArrayElementType::Fixnum, &[])
        });
        assert!(forms.literal(array).is_ok(), "slot {slot}");
        forms.break_slot(array, slot);
        assert_eq!(
            forms.literal(array),
            Err(FrontError::Object(ObjectError::Layout)),
            "slot {slot}"
        );
    }
}
