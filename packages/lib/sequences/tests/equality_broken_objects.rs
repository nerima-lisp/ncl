//! `EQUAL` and `EQUALP` report a malformed object instead of answering,
//! whichever side holds it.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, LispError, ObjectError, Runtime,
    StorageCondition, ThreadContext, Word, allocate, array_offset, get, make_bignum_from_i128,
    make_complex, make_double, make_ratio, make_simple_vector, make_specialized_array, make_string,
    make_structure, number_offset, put, simple_vector_offset, specialized_array_offset,
    string_offset, structure_offset, widetag,
};

const PREDICATES: [&str; 2] = ["EQUAL", "EQUALP"];

/// The payload words of a hash table that refer to its two storage vectors.
const TABLE_KV_SLOT: usize = 11;
const TABLE_INDEX_SLOT: usize = 12;

/// The payload words of a rank-one array that follow its single dimension.
const FILL_POINTER_SLOT: usize = array_offset::DYNAMIC_BASE + 1;
const FLAGS_SLOT: usize = array_offset::DYNAMIC_BASE + 4;

/// The errors a comparison can signal here, in the order of their codes.
const fn signalled_errors() -> [ObjectError; 3] {
    [
        ObjectError::TypeError,
        ObjectError::Layout,
        ObjectError::Storage(StorageCondition::ThreadNotRegistered),
    ]
}

/// Stands in for the condition system: the condition is the code of the object
/// error that the builtin signalled.
fn encode_condition(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    let LispError::Object(error) = error else {
        return Err(ObjectError::Unsupported);
    };
    let code = signalled_errors()
        .iter()
        .position(|known| *known == error)
        .ok_or(ObjectError::Unsupported)?;
    Ok(Word::fixnum(
        i64::try_from(code).map_err(|_| ObjectError::Layout)?,
    ))
}

struct Heap {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Heap {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_lib_sequences::register(&runtime, &mut ctx)?;
        runtime.register_lisp_error_converter(encode_condition);
        Ok(Self { runtime, ctx })
    }

    fn root(&self, word: Word) -> Result<HeapRootedWord, ObjectError> {
        HeapRootedWord::new(&self.ctx, word)
    }

    /// The answer of `name`, or the object error it signalled.
    fn call(
        &mut self,
        name: &str,
        left: &HeapRootedWord,
        right: &HeapRootedWord,
    ) -> Result<Word, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let result = self
            .runtime
            .call_builtin(&mut self.ctx, function, &[left.get(), right.get()]);
        let Some(condition) = self.ctx.take_pending_condition() else {
            return result;
        };
        let code = condition
            .as_fixnum()
            .and_then(|code| usize::try_from(code).ok())
            .ok_or(ObjectError::Layout)?;
        Err(*signalled_errors().get(code).ok_or(ObjectError::Layout)?)
    }

    fn assert_rejected(
        &mut self,
        predicate: &str,
        broken: &HeapRootedWord,
        sound: &HeapRootedWord,
        expected: ObjectError,
        case: &str,
    ) {
        for (side, left, right) in [("left", broken, sound), ("right", sound, broken)] {
            assert_eq!(
                self.call(predicate, left, right),
                Err(expected),
                "{predicate} with {case} on the {side}"
            );
        }
    }

    /// Two objects from `build` are equal until `slot` of one is overwritten.
    fn check_overwritten(
        &mut self,
        predicate: &str,
        build: impl Fn(&mut Self) -> Result<HeapRootedWord, ObjectError>,
        slot: usize,
        value: Word,
        expected: ObjectError,
        case: &str,
    ) -> Result<(), ObjectError> {
        let sound = build(self)?;
        let broken = build(self)?;
        assert_eq!(
            self.call(predicate, &broken, &sound)?,
            Word::TRUE,
            "{predicate} before {case}"
        );
        self.ctx.write_object_slot(broken.get(), slot, value)?;
        self.assert_rejected(predicate, &broken, &sound, expected, case);
        Ok(())
    }

    /// An object of `tag` whose payload ends after `payload`.
    fn truncated(&mut self, tag: u8, payload: &[Word]) -> Result<HeapRootedWord, ObjectError> {
        let object = allocate(&mut self.ctx, &self.runtime, tag, payload.len())?;
        for (slot, value) in payload.iter().enumerate() {
            put(&mut self.ctx, object, slot, *value)?;
        }
        self.root(object)
    }

    fn string(&mut self) -> Result<HeapRootedWord, ObjectError> {
        let string = make_string(&mut self.ctx, &self.runtime, &['a'])?;
        self.root(string)
    }

    fn vector(&mut self) -> Result<HeapRootedWord, ObjectError> {
        let element = Word::character(u32::from('a'));
        let vector = make_simple_vector(&mut self.ctx, &self.runtime, &[element])?;
        self.root(vector)
    }

    fn bits(&mut self) -> Result<HeapRootedWord, ObjectError> {
        let bits = make_specialized_array(
            &mut self.ctx,
            &self.runtime,
            ArrayElementType::Bit,
            &[Word::fixnum(1)],
        )?;
        self.root(bits)
    }

    fn array(
        &mut self,
        element_type: ArrayElementType,
        fill_pointer: Option<usize>,
    ) -> Result<HeapRootedWord, ObjectError> {
        let array = make_array(
            &mut self.ctx,
            &self.runtime,
            &[1],
            ArrayOptions {
                element_type,
                initial_element: element_type.default_initial_element(),
                adjustable: false,
                fill_pointer,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?;
        self.root(array)
    }

    fn bignum(&mut self) -> Result<HeapRootedWord, ObjectError> {
        let number = make_bignum_from_i128(&mut self.ctx, &self.runtime, 1 << 90)?;
        self.root(number.into())
    }

    fn double(&mut self) -> Result<HeapRootedWord, ObjectError> {
        let number = make_double(&mut self.ctx, &self.runtime, 0.5)?;
        self.root(number.into())
    }

    fn ratio(&mut self, numerator: Word, denominator: Word) -> Result<HeapRootedWord, ObjectError> {
        let number = make_ratio(&mut self.ctx, &self.runtime, numerator, denominator)?;
        self.root(number.into())
    }

    fn complex(&mut self, real: Word, imag: Word) -> Result<HeapRootedWord, ObjectError> {
        let number = make_complex(&mut self.ctx, &self.runtime, real, imag)?;
        self.root(number.into())
    }

    /// A bignum whose limb count is not a fixnum, and an intact one of the
    /// same value.
    fn broken_and_sound_bignum(&mut self) -> Result<(HeapRootedWord, HeapRootedWord), ObjectError> {
        let broken = self.bignum()?;
        let sound = self.bignum()?;
        self.ctx
            .write_object_slot(broken.get(), number_offset::LIMB_COUNT, Word::NIL)?;
        Ok((broken, sound))
    }

    fn table(&mut self, key: &HeapRootedWord) -> Result<HeapRootedWord, ObjectError> {
        let table = HashTable::new(
            &mut self.ctx,
            &self.runtime,
            HashTest::Equalp,
            Weakness::None,
        )?;
        let table = self.root(table.as_word())?;
        HashTable::from_word(table.get()).insert(
            &mut self.ctx,
            &self.runtime,
            key.get(),
            Word::fixnum(1),
        )?;
        Ok(table)
    }
}

#[test]
fn malformed_strings_and_vectors_are_rejected() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    heap.check_overwritten(
        "EQUALP",
        Heap::string,
        string_offset::LENGTH,
        Word::NIL,
        ObjectError::Layout,
        "a string length that is not a fixnum",
    )?;
    for predicate in PREDICATES {
        heap.check_overwritten(
            predicate,
            Heap::string,
            string_offset::DATA,
            Word::fixnum(0),
            ObjectError::Layout,
            "a string element that is not a character",
        )?;
    }
    // A string beside a vector of characters is compared as two arrays.
    for (slot, case) in [
        (string_offset::LENGTH, "a string length beside a vector"),
        (string_offset::DATA, "a string element beside a vector"),
    ] {
        let string = heap.string()?;
        let vector = heap.vector()?;
        assert_eq!(heap.call("EQUALP", &string, &vector)?, Word::TRUE, "{case}");
        heap.ctx.write_object_slot(string.get(), slot, Word::NIL)?;
        heap.assert_rejected("EQUALP", &string, &vector, ObjectError::Layout, case);
    }
    heap.check_overwritten(
        "EQUALP",
        Heap::vector,
        simple_vector_offset::LENGTH,
        Word::NIL,
        ObjectError::Layout,
        "a vector length that is not a fixnum",
    )?;
    let sound = heap.vector()?;
    let short = heap.truncated(widetag::SIMPLE_VECTOR, &[Word::fixnum(1)])?;
    heap.assert_rejected(
        "EQUALP",
        &short,
        &sound,
        ObjectError::Storage(StorageCondition::ThreadNotRegistered),
        "a vector shorter than its length",
    );
    Ok(())
}

#[test]
fn malformed_arrays_are_rejected() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let bit_array = |heap: &mut Heap| heap.array(ArrayElementType::Bit, None);
    let filled = |heap: &mut Heap| heap.array(ArrayElementType::T, Some(1));
    for predicate in PREDICATES {
        heap.check_overwritten(
            predicate,
            bit_array,
            array_offset::RANK,
            Word::NIL,
            ObjectError::Layout,
            "an array rank that is not a fixnum",
        )?;
        heap.check_overwritten(
            predicate,
            Heap::bits,
            specialized_array_offset::LENGTH,
            Word::NIL,
            ObjectError::Layout,
            "a bit vector length that is not a fixnum",
        )?;
        heap.check_overwritten(
            predicate,
            Heap::bits,
            specialized_array_offset::DATA,
            Word::NIL,
            ObjectError::Layout,
            "a bit vector word that is not a fixnum",
        )?;
    }
    // Only EQUAL asks for the element type: EQUALP compares any two arrays.
    heap.check_overwritten(
        "EQUAL",
        bit_array,
        array_offset::ELEMENT_TYPE,
        Word::NIL,
        ObjectError::Layout,
        "an unknown array element type",
    )?;
    heap.check_overwritten(
        "EQUALP",
        filled,
        FLAGS_SLOT,
        Word::NIL,
        ObjectError::Layout,
        "array flags that are not a fixnum",
    )?;
    heap.check_overwritten(
        "EQUALP",
        filled,
        FILL_POINTER_SLOT,
        Word::NIL,
        ObjectError::Layout,
        "a fill pointer that is not a fixnum",
    )?;
    Ok(())
}

#[test]
fn an_array_whose_size_overflows_is_rejected() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let dimension = i64::try_from(1_u64 << 33).map_err(|_| ObjectError::Layout)?;
    let header = [
        ArrayElementType::T.as_word(),
        Word::fixnum(2),
        Word::fixnum(dimension),
        Word::fixnum(dimension),
    ];
    let first = heap.truncated(widetag::NON_SIMPLE_ARRAY, &header)?;
    let second = heap.truncated(widetag::NON_SIMPLE_ARRAY, &header)?;
    heap.assert_rejected(
        "EQUALP",
        &first,
        &second,
        ObjectError::Layout,
        "dimensions whose product overflows",
    );
    Ok(())
}

#[test]
fn malformed_structures_are_rejected() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let layout = heap.runtime.register_structure_layout(1)?;
    let build = |heap: &mut Heap| {
        let structure = make_structure(&mut heap.ctx, &heap.runtime, layout, &[Word::fixnum(1)])?;
        heap.root(structure)
    };
    heap.check_overwritten(
        "EQUALP",
        build,
        structure_offset::LAYOUT,
        Word::NIL,
        ObjectError::Layout,
        "a layout that is not a fixnum",
    )?;

    let unregistered = [Word::fixnum(i64::from(u32::MAX)), Word::fixnum(1)];
    let first = heap.truncated(widetag::STRUCTURE, &unregistered)?;
    let second = heap.truncated(widetag::STRUCTURE, &unregistered)?;
    heap.assert_rejected(
        "EQUALP",
        &first,
        &second,
        ObjectError::Layout,
        "a layout that was never registered",
    );

    let sound = build(&mut heap)?;
    let id = get(
        &heap.ctx,
        sound.get(),
        widetag::STRUCTURE,
        structure_offset::LAYOUT,
    )?;
    let short = heap.truncated(widetag::STRUCTURE, &[id])?;
    heap.assert_rejected(
        "EQUALP",
        &short,
        &sound,
        ObjectError::Storage(StorageCondition::ThreadNotRegistered),
        "a structure without its slot",
    );
    Ok(())
}

#[test]
fn truncated_numbers_are_rejected() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let missing = ObjectError::Storage(StorageCondition::ThreadNotRegistered);
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let bignum = heap.bignum()?;
    let double = heap.double()?;
    let ratio = heap.ratio(one, two)?;
    let complex = heap.complex(one, two)?;
    for (predicate, sound, tag, payload, case) in [
        ("EQUAL", &bignum, widetag::BIGNUM, vec![], "no sign"),
        ("EQUAL", &double, widetag::DOUBLE_FLOAT, vec![], "no bits"),
        ("EQUAL", &ratio, widetag::RATIO, vec![], "no numerator"),
        ("EQUAL", &ratio, widetag::RATIO, vec![one], "no denominator"),
        ("EQUAL", &complex, widetag::COMPLEX, vec![], "no real part"),
        (
            "EQUAL",
            &complex,
            widetag::COMPLEX,
            vec![one],
            "no imaginary part",
        ),
        ("EQUALP", &complex, widetag::COMPLEX, vec![], "no real part"),
        (
            "EQUALP",
            &complex,
            widetag::COMPLEX,
            vec![one],
            "no imaginary part",
        ),
    ] {
        let broken = heap.truncated(tag, &payload)?;
        heap.assert_rejected(predicate, &broken, sound, missing, case);
    }
    let real = heap.root(one)?;
    let broken = heap.truncated(widetag::COMPLEX, &[])?;
    heap.assert_rejected(
        "EQUALP",
        &broken,
        &real,
        missing,
        "a complex without parts beside a real",
    );
    Ok(())
}

#[test]
fn a_malformed_number_is_rejected_alone_and_as_a_component() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let one = Word::fixnum(1);
    let (broken, sound) = heap.broken_and_sound_bignum()?;
    heap.assert_rejected(
        "EQUAL",
        &broken,
        &sound,
        ObjectError::Layout,
        "a limb count",
    );
    let one_root = heap.root(one)?;
    let zero = heap.root(Word::fixnum(0))?;
    for (case, broken_parts, sound_parts) in [
        ("first", (&broken, &one_root), (&sound, &one_root)),
        ("second", (&one_root, &broken), (&one_root, &sound)),
    ] {
        let broken_ratio = heap.ratio(broken_parts.0.get(), broken_parts.1.get())?;
        let sound_ratio = heap.ratio(sound_parts.0.get(), sound_parts.1.get())?;
        heap.assert_rejected(
            "EQUAL",
            &broken_ratio,
            &sound_ratio,
            ObjectError::Layout,
            &format!("a ratio with a broken {case} part"),
        );
        let broken_complex = heap.complex(broken_parts.0.get(), broken_parts.1.get())?;
        let sound_complex = heap.complex(sound_parts.0.get(), sound_parts.1.get())?;
        for predicate in PREDICATES {
            heap.assert_rejected(
                predicate,
                &broken_complex,
                &sound_complex,
                ObjectError::Layout,
                &format!("a complex with a broken {case} part"),
            );
        }
    }
    // Beside a real, the imaginary part is compared with zero first.
    for (parts, case) in [
        (
            (&one_root, &broken),
            "a broken imaginary part beside a real",
        ),
        ((&broken, &zero), "a broken real part beside a real"),
    ] {
        let complex = heap.complex(parts.0.get(), parts.1.get())?;
        heap.assert_rejected("EQUALP", &complex, &one_root, ObjectError::Layout, case);
    }
    Ok(())
}

#[test]
fn equalp_rejects_malformed_hash_tables() -> Result<(), ObjectError> {
    let mut heap = Heap::new()?;
    let build = |heap: &mut Heap| {
        let key = heap.string()?;
        heap.table(&key)
    };
    for (slot, case) in [
        (TABLE_KV_SLOT, "no key-value storage"),
        (TABLE_INDEX_SLOT, "no index storage"),
    ] {
        heap.check_overwritten(
            "EQUALP",
            build,
            slot,
            Word::NIL,
            ObjectError::TypeError,
            case,
        )?;
    }

    let sound_key = heap.string()?;
    let sound = heap.table(&sound_key)?;
    let broken_key = heap.string()?;
    let broken = heap.table(&broken_key)?;
    assert_eq!(heap.call("EQUALP", &broken, &sound)?, Word::TRUE);
    heap.ctx
        .write_object_slot(broken_key.get(), string_offset::LENGTH, Word::NIL)?;
    heap.assert_rejected(
        "EQUALP",
        &broken,
        &sound,
        ObjectError::Layout,
        "a malformed key",
    );
    Ok(())
}
