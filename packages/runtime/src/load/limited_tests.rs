#![expect(clippy::unwrap_used, reason = "test inputs")]

use super::{TextError, read_bounded, read_text};
use std::io;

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
