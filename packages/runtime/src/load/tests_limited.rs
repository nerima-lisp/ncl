#![expect(clippy::unwrap_used, reason = "test inputs")]

use super::{
    FASL_LIMIT, LIMIT, TextError, read_bounded, read_file, read_load_file, read_stream, read_text,
    validate_load_size,
};
use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};
use std::io;
use std::io::Write;

#[test]
fn byte_input_stops_at_the_limit() {
    assert_eq!(read_bounded(&b"abcd"[..], 4).unwrap(), b"abcd");
    assert_eq!(
        read_bounded(&b"abcde"[..], 4).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        read_bounded(io::repeat(b'x'), 4).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn load_size_allows_fasl_overhead_but_not_oversized_source() {
    assert_eq!(validate_load_size(b"abc".to_vec(), 3).unwrap(), b"abc");
    assert_eq!(
        validate_load_size(b"abcd".to_vec(), 3).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        validate_load_size(b"NCLFASL\0".to_vec(), 7).unwrap(),
        b"NCLFASL\0"
    );
}

#[test]
fn character_input_counts_utf8_bytes_and_terminates() {
    let mut chars = "aéz".chars();
    assert_eq!(
        read_text(|| Ok::<_, ()>(chars.next()), 4).ok().unwrap(),
        "aéz"
    );
    let mut chars = "aézz".chars();
    assert!(matches!(
        read_text(|| Ok::<_, ()>(chars.next()), 4),
        Err(TextError::TooLarge)
    ));
    let mut count = 0;
    let result = read_text(
        || {
            count += 1;
            Ok::<_, ()>(Some('x'))
        },
        4,
    );
    assert!(matches!(result, Err(TextError::TooLarge)));
    assert_eq!(count, 5);
}

#[test]
fn oversized_file_is_rejected() -> io::Result<()> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("ncl-limited-{}-{unique}.lisp", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let result = file.set_len(u64::try_from(LIMIT).unwrap() + 1);
    let read_result = result.and_then(|()| read_file(&path));
    drop(file);
    std::fs::remove_file(&path)?;
    assert_eq!(read_result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn fasl_file_read_accepts_overhead_and_rejects_excess() -> io::Result<()> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = std::env::temp_dir().join(format!("ncl-fasl-limit-{}-{unique}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(b"NCLFASL\0")?;
    for size in [LIMIT + 1, FASL_LIMIT] {
        file.set_len(u64::try_from(size).unwrap())?;
        let bytes = read_load_file(&path)?;
        assert_eq!(bytes.len(), size);
        assert!(bytes.starts_with(b"NCLFASL\0"));
    }
    file.set_len(u64::try_from(FASL_LIMIT).unwrap() + 1)?;
    let error = read_load_file(&path).unwrap_err();
    drop(file);
    std::fs::remove_file(path)?;
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn stream_read_preserves_an_unavailable_read_char_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let stream = HeapRootedWord::new(&ctx, Word::NIL)?;
    assert_eq!(
        read_stream(&mut ctx, &runtime, &stream),
        Err(ObjectError::UndefinedFunction)
    );
    Ok(())
}

#[test]
fn bounded_input_propagates_reader_errors() {
    struct FailingReader;
    impl io::Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
    }
    assert_eq!(
        read_bounded(FailingReader, 4).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(matches!(
        read_text(|| Err::<Option<char>, _>(io::ErrorKind::UnexpectedEof), 4),
        Err(TextError::Input(io::ErrorKind::UnexpectedEof))
    ));
    if let Ok(limit) = usize::try_from(u64::MAX) {
        assert_eq!(
            read_bounded(io::empty(), limit).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
