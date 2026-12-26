use super::{CALL_ARGUMENTS_LIMIT, NativeWordCopyError, Word, copy_native_words};

#[test]
fn copies_exposed_native_words() -> Result<(), Box<dyn std::error::Error>> {
    let words = [
        Word::fixnum(1),
        Word::fixnum(2),
        Word::fixnum(3),
        Word::fixnum(4),
        Word::fixnum(5),
    ];
    let address = u64::try_from(words.as_ptr().expose_provenance())?;
    // check-added-lines: allow(panic) test assertion
    assert_eq!(copy_native_words(address, words.len()), Ok(words.to_vec()));
    Ok(())
}

#[test]
fn rejects_null_native_words_pointer() {
    // check-added-lines: allow(panic) test assertion
    assert_eq!(copy_native_words(0, 1), Err(NativeWordCopyError::Null));
}

#[test]
fn rejects_native_words_count_above_isize_slice_limit() {
    let alignment = std::mem::align_of::<Word>();
    let address = u64::try_from(alignment).unwrap_or(0);
    // check-added-lines: allow(panic) test assertion
    assert_eq!(
        copy_native_words(1, CALL_ARGUMENTS_LIMIT),
        Err(NativeWordCopyError::Unaligned)
    );
    // check-added-lines: allow(panic) test assertion
    assert_eq!(
        copy_native_words(address, CALL_ARGUMENTS_LIMIT),
        Err(NativeWordCopyError::AddressOutOfRange)
    );
    // check-added-lines: allow(panic) test assertion
    assert_eq!(
        copy_native_words(address, CALL_ARGUMENTS_LIMIT + 1),
        Err(NativeWordCopyError::CountTooLarge)
    );
}
