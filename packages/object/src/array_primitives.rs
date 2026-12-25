use crate::{
    Bignum, ObjectError, ObjectRef, Runtime, ThreadContext, Word, allocate, classify_object, get,
    layout, with_rooted_slice,
};
use core::cell::Cell;

/// Element type tags represented by specialized array objects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ArrayElementType {
    T = 0,
    Bit = 1,
    Character = 2,
    BaseChar = 3,
    Fixnum = 4,
    Signed = 5,
    Unsigned = 6,
    SingleFloat = 7,
    DoubleFloat = 8,
    /// The empty type: no value is an element.
    Nil = 9,
}

impl ArrayElementType {
    /// Bits in one payload word of a simple bit vector, lowest index in the
    /// lowest bit. The bits past the end of the vector are zero.
    pub const BITS_PER_WORD: usize = 32;

    /// The element type tag as an array object stores it.
    #[must_use]
    pub const fn as_word(self) -> Word {
        Word::fixnum(match self {
            Self::T => 0,
            Self::Bit => 1,
            Self::Character => 2,
            Self::BaseChar => 3,
            Self::Fixnum => 4,
            Self::Signed => 5,
            Self::Unsigned => 6,
            Self::SingleFloat => 7,
            Self::DoubleFloat => 8,
            Self::Nil => 9,
        })
    }

    const fn elements_per_word(self) -> usize {
        match self {
            Self::Bit => Self::BITS_PER_WORD,
            Self::T
            | Self::Character
            | Self::BaseChar
            | Self::Fixnum
            | Self::Signed
            | Self::Unsigned
            | Self::SingleFloat
            | Self::DoubleFloat
            | Self::Nil => 1,
        }
    }

    /// Payload words a specialized array of `length` elements uses for them.
    #[must_use]
    pub const fn data_words(self, length: usize) -> usize {
        length.div_ceil(self.elements_per_word())
    }

    /// The payload words that represent `elements` in a specialized array.
    ///
    /// # Errors
    /// Returns [`ObjectError::TypeError`] when an element of a bit vector is not a bit.
    pub fn encode(self, elements: &[Word]) -> Result<Vec<Word>, ObjectError> {
        if self != Self::Bit {
            return Ok(elements.to_vec());
        }
        elements
            .chunks(Self::BITS_PER_WORD)
            .map(|bits| {
                bits.iter()
                    .rev()
                    .try_fold(0_i64, |word, bit| match bit.as_fixnum() {
                        Some(bit @ (0 | 1)) => Ok(word << 1 | bit),
                        Some(_) | None => Err(ObjectError::TypeError),
                    })
                    .map(Word::fixnum)
            })
            .collect()
    }

    /// The value new elements take when the caller supplies no initial element.
    ///
    /// A vector of element type `nil` is a string, whose readers expect
    /// characters, although no value is an element of it.
    #[must_use]
    pub const fn default_initial_element(self) -> Word {
        match self {
            Self::Bit | Self::Fixnum | Self::Signed | Self::Unsigned => Word::fixnum(0),
            Self::Character | Self::BaseChar | Self::Nil => Word::character(0),
            Self::T | Self::SingleFloat | Self::DoubleFloat => Word::NIL,
        }
    }

    /// Decode an array element type tag stored as a fixnum.
    ///
    /// # Errors
    /// Returns [`ObjectError::Layout`] when the tag is not supported.
    pub fn from_word(word: Word) -> Result<Self, ObjectError> {
        match word.as_fixnum().and_then(|value| u8::try_from(value).ok()) {
            Some(0) => Ok(Self::T),
            Some(1) => Ok(Self::Bit),
            Some(2) => Ok(Self::Character),
            Some(3) => Ok(Self::BaseChar),
            Some(4) => Ok(Self::Fixnum),
            Some(5) => Ok(Self::Signed),
            Some(6) => Ok(Self::Unsigned),
            Some(7) => Ok(Self::SingleFloat),
            Some(8) => Ok(Self::DoubleFloat),
            Some(9) => Ok(Self::Nil),
            // check-added-lines: allow(wildcard) unsupported element type codes return a layout error
            _ => Err(ObjectError::Layout),
        }
    }
}

/// Validate a value against the element tag in an array representation.
///
/// # Errors
/// Returns [`ObjectError::TypeError`] when the value does not match the tag.
pub fn validate_array_element(
    ctx: &ThreadContext,
    element_type: ArrayElementType,
    value: Word,
) -> Result<Word, ObjectError> {
    let valid = match element_type {
        ArrayElementType::Bit => matches!(value.as_fixnum(), Some(0 | 1)),
        ArrayElementType::Character | ArrayElementType::BaseChar => value.is_character(),
        ArrayElementType::Fixnum => value.as_fixnum().is_some(),
        ArrayElementType::Signed => matches!(
            classify_object(ctx, value),
            ObjectRef::Fixnum(_) | ObjectRef::Bignum(_)
        ),
        ArrayElementType::Unsigned => match classify_object(ctx, value) {
            ObjectRef::Fixnum(value) => value >= 0,
            ObjectRef::Bignum(value) => !crate::bignum_sign(ctx, Bignum::from_word(value))?,
            // check-added-lines: allow(wildcard) non-integer objects are invalid in unsigned arrays
            _ => false,
        },
        ArrayElementType::SingleFloat | ArrayElementType::DoubleFloat | ArrayElementType::T => true,
        ArrayElementType::Nil => false,
    };
    valid.then_some(value).ok_or(ObjectError::TypeError)
}

/// Allocate a specialized array from its element tag and initial representation words.
///
/// # Errors
/// Returns [`ObjectError`] when the element tag, values, or allocation are invalid.
pub fn make_specialized_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    values: &[Word],
) -> Result<Word, ObjectError> {
    if element_type == ArrayElementType::T {
        return Err(ObjectError::TypeError);
    }
    for value in values.iter().copied() {
        validate_array_element(ctx, element_type, value)?;
    }
    let length = Word::fixnum(i64::try_from(values.len()).map_err(|_| ObjectError::Layout)?);
    let data = element_type.encode(values)?;
    with_rooted_slice(ctx, &data, |ctx, data| {
        let tag = layout::widetag::SPECIALIZED_ARRAY;
        let words = data
            .len()
            .checked_add(layout::specialized_array_offset::DATA)
            .ok_or(ObjectError::Layout)?;
        let object = allocate(ctx, runtime, tag, words)?;
        let header = [element_type.as_word(), length];
        ctx.write_object_words(
            object,
            tag,
            layout::specialized_array_offset::ELEMENT_TYPE,
            header.into_iter(),
        )?;
        ctx.write_object_words(
            object,
            tag,
            layout::specialized_array_offset::DATA,
            data.iter().copied(),
        )?;
        Ok(object)
    })
}

/// Where a specialized array keeps one element.
struct Place {
    element_type: ArrayElementType,
    slot: usize,
    /// Bit position in the word; zero unless the array packs its elements.
    shift: usize,
    word: Word,
}

impl Place {
    fn find(
        widetag: u8,
        payload: &dyn Fn(usize) -> Option<Word>,
        index: usize,
    ) -> Result<Self, ObjectError> {
        if widetag != layout::widetag::SPECIALIZED_ARRAY {
            return Err(ObjectError::TypeError);
        }
        let read = |slot| payload(slot).ok_or(ObjectError::Layout);
        let length = read(layout::specialized_array_offset::LENGTH)?
            .as_fixnum()
            .and_then(|length| usize::try_from(length).ok())
            .ok_or(ObjectError::Layout)?;
        if index >= length {
            return Err(ObjectError::TypeError);
        }
        let element_type =
            ArrayElementType::from_word(read(layout::specialized_array_offset::ELEMENT_TYPE)?)?;
        let packed = element_type.elements_per_word();
        let slot = layout::specialized_array_offset::DATA + index / packed;
        Ok(Self {
            element_type,
            slot,
            shift: index % packed,
            word: read(slot)?,
        })
    }

    /// The word that holds `value` at this place and keeps its neighbours.
    fn with_element(&self, value: Word) -> Result<Word, ObjectError> {
        if self.element_type != ArrayElementType::Bit {
            return Ok(value);
        }
        let word = self.word.as_fixnum().ok_or(ObjectError::Layout)?;
        let bit = value.as_fixnum().ok_or(ObjectError::TypeError)?;
        Ok(Word::fixnum(
            word & !(1 << self.shift) | (bit & 1) << self.shift,
        ))
    }
}

/// Read one specialized array element from its object representation. An array
/// of `nil` never stores an element, so every read yields its default.
///
/// # Errors
/// Returns [`ObjectError`] for an invalid array, element, or index.
pub fn specialized_array_ref(
    ctx: &ThreadContext,
    object: Word,
    index: usize,
) -> Result<Word, ObjectError> {
    let place = ctx
        .thread
        .with_object_words(object, |widetag, payload| {
            Place::find(widetag, payload, index)
        })
        .ok_or(ObjectError::TypeError)??;
    if place.element_type == ArrayElementType::Bit {
        let word = place.word.as_fixnum().ok_or(ObjectError::Layout)?;
        return Ok(Word::fixnum(word >> place.shift & 1));
    }
    if place.element_type == ArrayElementType::Nil {
        return Ok(place.word);
    }
    validate_array_element(ctx, place.element_type, place.word)
}

/// Write one specialized array element in its object representation.
///
/// # Errors
/// Returns [`ObjectError`] for an invalid array, element, or index.
pub fn specialized_array_set(
    ctx: &mut ThreadContext,
    object: Word,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    let value = validate_array_element(ctx, specialized_array_element_type(ctx, object)?, value)?;
    let stored = Cell::new(value);
    let mut failure = ObjectError::TypeError;
    ctx.thread
        .store_chosen_object_words(
            object,
            core::iter::once(()).map(|()| stored.get()),
            |widetag, payload| {
                let chosen = Place::find(widetag, payload, index)
                    .and_then(|place| Ok((place.slot, place.with_element(value)?)));
                match chosen {
                    Ok((slot, word)) => {
                        stored.set(word);
                        Some(slot)
                    }
                    Err(error) => {
                        failure = error;
                        None
                    }
                }
            },
        )
        .ok_or(failure)
}

/// Return the dimensions encoded in an array object's representation.
///
/// # Errors
/// Returns [`ObjectError`] for a non-array or malformed layout.
pub fn array_dimensions(ctx: &ThreadContext, object: Word) -> Result<Vec<usize>, ObjectError> {
    let classification = classify_object(ctx, object);
    if let ObjectRef::SimpleVector(word) = classification {
        return Ok(vec![crate::simple_vector_length(ctx, word)?]);
    }
    if let ObjectRef::String(word) = classification {
        return Ok(vec![crate::string_length(ctx, word)?]);
    }
    if let ObjectRef::SpecializedArray(word) = classification {
        return Ok(vec![length(
            ctx,
            word,
            layout::widetag::SPECIALIZED_ARRAY,
            layout::specialized_array_offset::LENGTH,
        )?]);
    }
    if let ObjectRef::Array(word) = classification {
        let rank = length(
            ctx,
            word,
            layout::widetag::NON_SIMPLE_ARRAY,
            layout::array_offset::RANK,
        )?;
        return (0..rank)
            .map(|index| {
                length(
                    ctx,
                    word,
                    layout::widetag::NON_SIMPLE_ARRAY,
                    layout::array_offset::DYNAMIC_BASE + index,
                )
            })
            .collect();
    }
    Err(ObjectError::TypeError)
}

/// Return the element type tag stored in a specialized array object.
///
/// # Errors
/// Returns [`ObjectError`] for a non-specialized array or malformed tag.
fn kind(ctx: &ThreadContext, object: Word) -> Result<ArrayElementType, ObjectError> {
    ArrayElementType::from_word(get(
        ctx,
        object,
        layout::widetag::SPECIALIZED_ARRAY,
        layout::specialized_array_offset::ELEMENT_TYPE,
    )?)
}

/// Return the element type tag stored in a specialized array object.
///
/// # Errors
/// Returns [`ObjectError`] if the object is not a specialized array or its tag is malformed.
pub fn specialized_array_element_type(
    ctx: &ThreadContext,
    object: Word,
) -> Result<ArrayElementType, ObjectError> {
    kind(ctx, object)
}

fn length(ctx: &ThreadContext, object: Word, tag: u8, slot: usize) -> Result<usize, ObjectError> {
    usize::try_from(
        get(ctx, object, tag, slot)?
            .as_fixnum()
            .ok_or(ObjectError::Layout)?,
    )
    .map_err(|_| ObjectError::Layout)
}
