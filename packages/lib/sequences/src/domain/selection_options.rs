use crate::domain::keywords::parse_keywords;
use ncl_object::{ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SelectionOptions {
    pub start: usize,
    pub end: Option<usize>,
    pub from_end: bool,
    pub count: Option<usize>,
    pub key: Option<Word>,
    pub test: Option<Word>,
    pub test_not: Option<Word>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PairSelectionOptions {
    pub(crate) selection: SelectionOptions,
    pub(crate) start1: Option<usize>,
    pub(crate) end1: End1Bound,
    pub(crate) start2: Option<usize>,
    pub(crate) end2: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum End1Bound {
    #[default]
    Omitted,
    Unbounded,
    Index(usize),
}

/// Which keywords a builtin family accepts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelectionOptionMode {
    /// FIND, POSITION, COUNT, REMOVE-DUPLICATES.
    Item,
    /// REMOVE and SUBSTITUTE, which also take `:count`.
    ItemCount,
    /// The `-IF` forms of [`Self::Item`], which take no test.
    Predicate,
    /// The `-IF` forms of [`Self::ItemCount`].
    PredicateCount,
    /// Set, association and tree operations.
    Tree,
    /// SORT, MERGE and the `-IF` tree substitutions.
    Key,
    /// SEARCH and MISMATCH.
    Pair,
}

impl SelectionOptionMode {
    const fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Item => &["KEY", "TEST", "TEST-NOT", "START", "END", "FROM-END"],
            Self::ItemCount => &[
                "KEY", "TEST", "TEST-NOT", "START", "END", "FROM-END", "COUNT",
            ],
            Self::Predicate => &["KEY", "START", "END", "FROM-END"],
            Self::PredicateCount => &["KEY", "START", "END", "FROM-END", "COUNT"],
            Self::Tree => &["KEY", "TEST", "TEST-NOT"],
            Self::Key => &["KEY"],
            Self::Pair => &[
                "KEY", "TEST", "TEST-NOT", "FROM-END", "START1", "END1", "START2", "END2",
            ],
        }
    }
}

fn parse_index(value: Word) -> Result<usize, ObjectError> {
    usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)
}

fn parse_bound(value: Word) -> Result<Option<usize>, ObjectError> {
    (value != Word::NIL).then(|| parse_index(value)).transpose()
}

fn parse_count(ctx: &ThreadContext, value: Word) -> Result<Option<usize>, ObjectError> {
    if value == Word::NIL {
        return Ok(None);
    }
    if let Some(count) = value.as_fixnum() {
        return Ok(Some(usize::try_from(count.max(0)).unwrap_or(usize::MAX)));
    }
    let ObjectRef::Bignum(count) = classify_object(ctx, value) else {
        return Err(ObjectError::TypeError);
    };
    let count = ncl_object::Bignum::from_word(count);
    if ncl_object::bignum_sign(ctx, count)? {
        return Ok(Some(0));
    }
    let magnitude = ncl_object::bignum_limbs(ctx, count)?
        .into_iter()
        .rev()
        .fold(0_u128, |value, limb| {
            value
                .saturating_mul(1_u128 << 32)
                .saturating_add(u128::from(limb))
        });
    Ok(Some(usize::try_from(magnitude).unwrap_or(usize::MAX)))
}

pub fn parse_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    mode: SelectionOptionMode,
) -> Result<(Vec<Word>, SelectionOptions), ObjectError> {
    let (positional, options) = parse_options_with_minimum(ctx, runtime, args, 2, mode)?;
    Ok((positional, options.selection))
}

pub fn parse_options_single(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<(Vec<Word>, SelectionOptions), ObjectError> {
    let (positional, options) =
        parse_options_with_minimum(ctx, runtime, args, 1, SelectionOptionMode::Item)?;
    Ok((positional, options.selection))
}

pub fn parse_pair_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<(Vec<Word>, PairSelectionOptions), ObjectError> {
    parse_options_with_minimum(ctx, runtime, args, 2, SelectionOptionMode::Pair)
}

pub fn parse_options_with_minimum(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    minimum: usize,
    mode: SelectionOptionMode,
) -> Result<(Vec<Word>, PairSelectionOptions), ObjectError> {
    let (positional, pairs) = args
        .split_at_checked(minimum)
        .ok_or(ObjectError::TypeError)?;
    let keywords = parse_keywords(ctx, runtime, pairs, mode.keywords())?;
    let options = PairSelectionOptions {
        selection: SelectionOptions {
            start: keywords
                .get("START")
                .map(parse_index)
                .transpose()?
                .unwrap_or(0),
            end: keywords.get("END").map(parse_bound).transpose()?.flatten(),
            from_end: keywords.get("FROM-END").is_some_and(|v| v != Word::NIL),
            count: keywords
                .get("COUNT")
                .map(|value| parse_count(ctx, value))
                .transpose()?
                .flatten(),
            key: keywords.get("KEY").filter(|key| *key != Word::NIL),
            test: keywords.get("TEST"),
            test_not: keywords.get("TEST-NOT"),
        },
        start1: keywords.get("START1").map(parse_index).transpose()?,
        end1: match keywords.get("END1").map(parse_bound).transpose()? {
            None => End1Bound::Omitted,
            Some(None) => End1Bound::Unbounded,
            Some(Some(index)) => End1Bound::Index(index),
        },
        start2: keywords.get("START2").map(parse_index).transpose()?,
        end2: keywords.get("END2").map(parse_bound).transpose()?.flatten(),
    };
    if options.selection.test.is_some() && options.selection.test_not.is_some() {
        return Err(ObjectError::TypeError);
    }
    Ok((positional.to_vec(), options))
}
