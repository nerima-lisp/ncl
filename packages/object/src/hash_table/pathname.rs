//! The parts of a pathname that `EQUAL` compares.

use super::HashTest;
use super::equality::{equal, string_equal};
use crate::object_access::get;
use crate::{
    ObjectError, ObjectRef, ThreadContext, classify_object, instance_offset, simple_vector_length,
    simple_vector_ref, symbol_name, widetag,
};
use ncl_sys::Word;

const PHYSICAL_CLASS_NAME: &str = "PATHNAME";
const CLASS_NAMES: [&str; 2] = [PHYSICAL_CLASS_NAME, "LOGICAL-PATHNAME"];
const VERSION_SLOT: usize = 1;

/// The slots of a pathname, or `None` for any other object.
///
/// A built-in class object is a vector that starts with its name as a string.
/// The name of a class that a program defines is a symbol, so such a class is
/// never taken for a pathname class.
///
/// The version `:NEWEST` of a physical pathname is given as `NIL`: the host file
/// system keeps one version of each file, so both name the same file.
///
/// # Errors
/// Returns an error for an invalid heap layout.
pub fn pathname_slots(ctx: &ThreadContext, word: Word) -> Result<Option<Vec<Word>>, ObjectError> {
    Ok(class_and_slots(ctx, word)?.map(|(_, slots)| slots))
}

fn class_and_slots(
    ctx: &ThreadContext,
    word: Word,
) -> Result<Option<(Word, Vec<Word>)>, ObjectError> {
    if ncl_sys::object_widetag(&ctx.thread, word) != Some(widetag::INSTANCE) {
        return Ok(None);
    }
    let class = get(ctx, word, widetag::INSTANCE, instance_offset::CLASS)?;
    if ncl_sys::object_widetag(&ctx.thread, class) != Some(widetag::SIMPLE_VECTOR)
        || simple_vector_length(ctx, class)? == 0
    {
        return Ok(None);
    }
    let name = simple_vector_ref(ctx, class, 0)?;
    if !CLASS_NAMES
        .iter()
        .any(|expected| string_equal(ctx, name, expected))
    {
        return Ok(None);
    }
    let slots = get(ctx, word, widetag::INSTANCE, instance_offset::SLOT_VECTOR)?;
    (0..simple_vector_length(ctx, slots)?)
        .map(|index| simple_vector_ref(ctx, slots, index))
        .collect::<Result<Vec<_>, _>>()
        .and_then(|mut slots| {
            if string_equal(ctx, name, PHYSICAL_CLASS_NAME)
                && let Some(version) = slots.get_mut(VERSION_SLOT)
                && is_newest(ctx, *version)?
            {
                *version = Word::NIL;
            }
            Ok(Some((class, slots)))
        })
}

/// Whether a version is `:NEWEST`. Every symbol that is a version is a keyword.
fn is_newest(ctx: &ThreadContext, version: Word) -> Result<bool, ObjectError> {
    Ok(
        matches!(classify_object(ctx, version), ObjectRef::Symbol(_))
            && string_equal(ctx, symbol_name(ctx, version)?, "NEWEST"),
    )
}

/// Whether both objects are pathnames of the same class with `EQUAL`
/// [`pathname_slots`].
///
/// # Errors
/// Returns an error for an invalid heap layout.
pub fn pathnames_equal(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    Ok(pathname_slot_pairs(ctx, left, right)?.is_some()
        && equal(ctx, HashTest::Equal, left, right)?)
}

/// The slot pairs that two pathnames of the same class still have to compare,
/// or `None` when the objects cannot be equal pathnames.
pub(super) fn pathname_slot_pairs(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
) -> Result<Option<Vec<(Word, Word)>>, ObjectError> {
    let (Some((left_class, left_slots)), Some((right_class, right_slots))) =
        (class_and_slots(ctx, left)?, class_and_slots(ctx, right)?)
    else {
        return Ok(None);
    };
    if left_class != right_class || left_slots.len() != right_slots.len() {
        return Ok(None);
    }
    Ok(Some(left_slots.into_iter().zip(right_slots).collect()))
}

#[cfg(test)]
mod tests {
    use super::{pathname_slots, pathnames_equal};
    use crate::hash_table::equality::{equal, hash_key};
    use crate::hash_table::{HashTable, HashTest, Weakness};
    use crate::{
        HeapRootedWord, Instance, ObjectError, Runtime, ThreadContext, instance_offset,
        make_instance, make_simple_vector, make_string, slot_set,
    };
    use ncl_sys::Word;

    fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        Ok((runtime, ctx))
    }

    fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
        make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
    }

    fn class(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &str,
    ) -> Result<HeapRootedWord, ObjectError> {
        let name = string(ctx, runtime, name)?;
        let class = make_simple_vector(ctx, runtime, &[name])?;
        HeapRootedWord::new(ctx, class)
    }

    fn instance(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        class: &HeapRootedWord,
        namestring: &str,
        rest: &[Word],
    ) -> Result<HeapRootedWord, ObjectError> {
        let mut slots = vec![string(ctx, runtime, namestring)?];
        slots.extend_from_slice(rest);
        let instance = make_instance(ctx, runtime, class.get(), &slots)?;
        HeapRootedWord::new(ctx, instance.into())
    }

    #[test]
    fn pathnames_are_compared_by_class_and_slots() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = setup()?;
        let host = class(&mut ctx, &runtime, "PATHNAME")?;
        let logical = class(&mut ctx, &runtime, "LOGICAL-PATHNAME")?;
        let version = Word::fixnum(1);
        let path = instance(&mut ctx, &runtime, &host, "a/b", &[version])?;
        let same = instance(&mut ctx, &runtime, &host, "a/b", &[version])?;
        assert_ne!(path.get(), same.get());
        assert!(pathnames_equal(&ctx, path.get(), same.get())?);
        for test in [HashTest::Equal, HashTest::Equalp] {
            assert!(equal(&ctx, test, path.get(), same.get())?);
            assert_eq!(
                hash_key(&ctx, test, path.get()),
                hash_key(&ctx, test, same.get())
            );
        }
        for test in [HashTest::Eq, HashTest::Eql] {
            assert!(!equal(&ctx, test, path.get(), same.get())?);
        }
        for (class, namestring, rest) in [
            (&host, "a/c", &[version][..]), // check-added-lines: allow(index) slice type
            (&host, "A/B", &[version]),
            (&host, "a/b", &[Word::fixnum(2)]),
            (&host, "a/b", &[]),
            (&logical, "a/b", &[version]),
        ] {
            let other = instance(&mut ctx, &runtime, class, namestring, rest)?;
            for test in [HashTest::Equal, HashTest::Equalp] {
                assert!(
                    !equal(&ctx, test, path.get(), other.get())?,
                    "{namestring} {rest:?} {test:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn other_instances_have_no_pathname_slots() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = setup()?;
        let named = class(&mut ctx, &runtime, "STREAM")?;
        let empty = make_simple_vector(&mut ctx, &runtime, &[])?;
        let empty = HeapRootedWord::new(&ctx, empty)?;
        let symbol_name = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
        let symbol_name = HeapRootedWord::new(&ctx, symbol_name)?;
        let no_class = HeapRootedWord::new(&ctx, Word::fixnum(1))?;
        for class in [&named, &empty, &symbol_name, &no_class] {
            let object = instance(&mut ctx, &runtime, class, "a", &[])?;
            let same = instance(&mut ctx, &runtime, class, "a", &[])?;
            assert_eq!(pathname_slots(&ctx, object.get()), Ok(None));
            assert!(!equal(&ctx, HashTest::Equal, object.get(), same.get())?);
        }
        assert_eq!(pathname_slots(&ctx, named.get()), Ok(None));
        assert_eq!(pathname_slots(&ctx, Word::NIL), Ok(None));
        Ok(())
    }

    #[test]
    fn equal_tables_find_pathname_keys_by_content() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = setup()?;
        let host = class(&mut ctx, &runtime, "PATHNAME")?;
        let key = instance(&mut ctx, &runtime, &host, "a/b", &[Word::NIL])?;
        let probe = instance(&mut ctx, &runtime, &host, "a/b", &[Word::NIL])?;
        for (test, expected) in [
            (HashTest::Eql, None),
            (HashTest::Equal, Some(Word::fixnum(7))),
            (HashTest::Equalp, Some(Word::fixnum(7))),
        ] {
            let table = HashTable::new(&mut ctx, &runtime, test, Weakness::None)?;
            table.insert(&mut ctx, &runtime, key.get(), Word::fixnum(7))?;
            assert_eq!(table.get(&mut ctx, probe.get()), Ok(expected), "{test:?}");
        }
        Ok(())
    }

    /// A pathname whose slot vector was overwritten with a fixnum.
    fn broken(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        class: &HeapRootedWord,
    ) -> Result<HeapRootedWord, ObjectError> {
        let path = instance(ctx, runtime, class, "a", &[])?;
        ctx.write_object_slot(path.get(), instance_offset::SLOT_VECTOR, Word::fixnum(1))?;
        Ok(path)
    }

    #[test]
    fn a_pathname_with_an_invalid_layout_is_an_error() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = setup()?;
        let host = class(&mut ctx, &runtime, "PATHNAME")?;
        let valid = instance(&mut ctx, &runtime, &host, "a", &[])?;
        let left = broken(&mut ctx, &runtime, &host)?;
        let right = broken(&mut ctx, &runtime, &host)?;
        let outer_left = instance(&mut ctx, &runtime, &host, "b", &[Word::NIL])?;
        let outer_right = instance(&mut ctx, &runtime, &host, "b", &[Word::NIL])?;
        slot_set(
            &mut ctx,
            Instance::from_word(outer_left.get()),
            1,
            left.get(),
        )?;
        slot_set(
            &mut ctx,
            Instance::from_word(outer_right.get()),
            1,
            right.get(),
        )?;
        for test in [HashTest::Equal, HashTest::Equalp] {
            for (left, right) in [
                (&left, &valid),
                (&valid, &left),
                (&left, &right),
                (&outer_left, &outer_right),
            ] {
                assert_eq!(
                    equal(&ctx, test, left.get(), right.get()),
                    Err(ObjectError::TypeError)
                );
            }
            for key in [&left, &outer_left] {
                assert_eq!(hash_key(&ctx, test, key.get()), Err(ObjectError::TypeError));
            }
        }
        Ok(())
    }
}
