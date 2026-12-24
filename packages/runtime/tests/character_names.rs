//! Character names round-trip through `CHAR-NAME`, `NAME-CHAR`, the reader and the printer.
use ncl_runtime::Runtime;

#[test]
fn ascii_character_names_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        ("(char-name #\\!)", "\"EXCLAMATION_MARK\""),
        ("(char-name #\\a)", "\"LATIN_SMALL_LETTER_A\""),
        ("(char-name #\\-)", "\"HYPHEN-MINUS\""),
        ("#\\less-than_sign", "#\\<"),
        ("(list #\\Nul #\\Bel #\\Esc)", "(#\\Nul #\\Bel #\\Esc)"),
        (
            "(let (bad)
               (dotimes (code 128 bad)
                 (let* ((c (code-char code))
                        (name (char-name c)))
                   (unless (and (eql c (read-from-string (prin1-to-string c)))
                                (or (null name)
                                    (and (eql c (name-char name))
                                         (eql c (read-from-string
                                                 (concatenate 'string \"#\\\\\" name))))))
                     (push code bad)))))",
            "NIL",
        ),
    ] {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}
