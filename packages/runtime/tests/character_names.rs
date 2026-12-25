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

fn check(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

/// The bodies of the ANSI tests named after `CHAR-NAME`:
/// `SET-SYNTAX-FROM-CHAR-TRAIT-X-*`.
#[test]
fn a_named_character_given_the_syntax_of_a_letter_reads_as_a_symbol()
-> Result<(), Box<dyn std::error::Error>> {
    check(&[(
        r##"(let ((bad nil) (count 0))
              (dolist (c (coerce "\\|!\"#$%&'()*,;<=>?@[]^_`~{}+-/abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ" 'list)
                         (list count bad))
                (incf count)
                (with-standard-io-syntax
                  (let ((*readtable* (copy-readtable nil)))
                    (setf (readtable-case *readtable*) :preserve)
                    (let* ((changed (set-syntax-from-char c #\X))
                           (sym (read-from-string (string c))))
                      (unless (and (> (length (char-name c)) 1)
                                   (eq changed t)
                                   (eq sym (find-symbol (string c)))
                                   (equal (symbol-name sym) (string c)))
                        (push (char-name c) bad)))))))"##,
        "(82 NIL)",
    )])
}

/// The bodies of `FORMAT.C.4A`, `FORMATTER.C.4A` and `SYNTAX.SHARP-BACKSLASH.6`
/// over the characters that have names.
#[test]
fn format_and_the_reader_agree_with_char_name() -> Result<(), Box<dyn std::error::Error>> {
    check(&[
        (
            r##"(let ((bad nil) (count 0))
                  (dotimes (code 256 (list count bad))
                    (let ((c (code-char code)))
                      (unless (graphic-char-p c)
                        (incf count)
                        (unless (and (string= (format nil "~:c" c) (char-name c))
                                     (string= (with-output-to-string (s)
                                                (funcall (formatter "~:C") s c))
                                              (char-name c)))
                          (push code bad))))))"##,
            "(65 NIL)",
        ),
        (
            r##"(let ((bad nil) (count 0))
                  (dotimes (code 256 (list count bad))
                    (let* ((c (code-char code)) (name (char-name c)))
                      (when name
                        (incf count)
                        (dolist (spelling (list name (string-downcase name) (string-upcase name)
                                                (string-capitalize name)))
                          (unless (eql c (read-from-string (concatenate 'string "#\\" spelling)))
                            (push spelling bad)))))))"##,
            "(160 NIL)",
        ),
    ])
}

#[test]
fn unknown_names_and_other_objects_are_refused() -> Result<(), Box<dyn std::error::Error>> {
    check(&[
        (r##"(name-char "Nosuch")"##, "NIL"),
        (r##"(char-name (code-char 233))"##, "NIL"),
        (
            r##"(handler-case (read-from-string "#\\Nosuch_name") (reader-error () :refused))"##,
            ":REFUSED",
        ),
        (
            r##"(handler-case (char-name 33) (type-error (e) (list (type-error-datum e) (type-error-expected-type e))))"##,
            "(33 CHARACTER)",
        ),
        (
            r##"(handler-case (name-char 33) (type-error (e) (type-error-datum e)))"##,
            "33",
        ),
    ])
}
