//! End-to-end tests for pathname designators, file streams, and the errors both report.

#![expect(
    clippy::expect_used,
    reason = "these tests expect a working runtime and a writable temporary directory"
)]

use ncl_runtime::Runtime;

/// `{dir}` in a source or in a result stands for the temporary directory of the test, and `{up}` for
/// the same directory relative to the current one.
type Case = (&'static str, &'static str);

/// `CAUGHT` turns an error into a list, and `TRIP` writes integers to a file and reads them back.
const PRELUDE: &[&str] = &[
    r#"(defvar *f* "{dir}/file")"#,
    r"(defmacro caught (form)
        `(handler-case ,form
           (file-error (c) (list :file (namestring (file-error-pathname c))))
           (type-error (c) (list :type (type-error-datum c) (type-error-expected-type c)))
           (program-error () :program)
           (error () :error)))",
    r"(defmacro blames (datum form)
        `(let ((s ,datum))
           (handler-case ,form
             (type-error (c)
               (list (eq s (type-error-datum c)) (type-error-expected-type c))))))",
    r"(defmacro fails (form) `(handler-case (progn ,form nil) (error () t)))",
    r"(defun trip (type values)
        (with-open-file (s *f* :direction :output :if-exists :supersede :element-type type)
          (dolist (v values) (write-byte v s)))
        (with-open-file (s *f* :element-type type)
          (let ((read nil))
            (do ((b (read-byte s nil) (read-byte s nil))) ((null b)) (push b read))
            (list (equal values (reverse read)) (file-length s) (file-position s)))))",
];

fn check(label: &str, cases: &[Case]) {
    let directory = std::env::temp_dir().join(format!("ncl-{label}-{}", std::process::id()));
    let current = std::env::current_dir().expect("current directory");
    let depth = current.components().count();
    // `{dir}` is deeper than the current directory, so resolving `{up}` from inside it cannot reach
    // the root and find the right file by accident.
    let name = directory.to_string_lossy().into_owned() + &"/d".repeat(depth);
    std::fs::create_dir_all(&name).expect("temporary directory");
    let relative = "../".repeat(depth - 1) + name.trim_start_matches('/');
    let mut runtime = Runtime::new().expect("runtime");
    for form in PRELUDE {
        runtime
            .eval(&form.replace("{dir}", &name))
            .expect("prelude form");
    }
    let mut wrong = Vec::new();
    for (source, expected) in cases {
        let source = format!("(prin1-to-string (caught {source}))")
            .replace("{dir}", &name)
            .replace("{up}", &relative);
        let actual = runtime
            .eval(&source)
            .map(|value| runtime.format_result(value));
        let expected = format!("{:?}", expected.replace("{dir}", &name));
        if actual.as_ref().ok() != Some(&expected) {
            wrong.push(format!(
                "{source}\n  expected {expected}\n  actual   {actual:?}"
            ));
        }
    }
    std::fs::remove_dir_all(&directory).expect("remove the temporary directory");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn pathname_components_survive_construction_and_merging() {
    check(
        "pathname_components_survive_construction_and_merging",
        &[
            (
                r#"(pathname-name (make-array 3 :element-type 'character :initial-contents "abc" :fill-pointer 2))"#,
                r#""ab""#,
            ),
            (r#"(namestring (make-pathname :name "foo"))"#, r#""foo""#),
            (r#"(pathname-type (make-pathname :type "lsp"))"#, r#""lsp""#),
            (r#"(pathname-name (make-pathname :type "lsp"))"#, "NIL"),
            (
                r#"(namestring (merge-pathnames (make-pathname :type "lsp") "/a/b.c" nil))"#,
                r#""/a/b.lsp""#,
            ),
            (
                r#"(namestring (merge-pathnames "x" "/a/b.c"))"#,
                r#""/a/x.c""#,
            ),
            (
                r#"(namestring (merge-pathnames "c/d" "/a/b.e"))"#,
                r#""/a/c/d.e""#,
            ),
            (
                r#"(namestring (merge-pathnames "" "/a/b.c"))"#,
                r#""/a/b.c""#,
            ),
            (
                r#"(namestring (merge-pathnames "/x/" "/a/b.c"))"#,
                r#""/x/b.c""#,
            ),
            (r#"(pathname-name "*.c")"#, ":WILD"),
            (
                "(pathname-directory (make-pathname :directory :wild))",
                "(:ABSOLUTE :WILD)",
            ),
            (
                r#"(pathname-directory (make-pathname :directory '(:absolute "a" :wild)))"#,
                r#"(:ABSOLUTE "a" :WILD)"#,
            ),
            ("(pathname 3)", "(:TYPE 3 STRING)"),
            (
                r#"(blames (make-string-input-stream "") (pathname s))"#,
                "(T STRING)",
            ),
        ],
    );
}

#[test]
fn an_explicit_relative_directory_is_not_an_unspecified_one() {
    check(
        "an_explicit_relative_directory_is_not_an_unspecified_one",
        &[
            (
                "(pathname-directory (make-pathname :directory '(:relative)))",
                "(:RELATIVE)",
            ),
            ("(pathname-directory (make-pathname :directory nil))", "NIL"),
            (
                r#"(namestring (make-pathname :directory '(:relative) :name "x"))"#,
                r#""./x""#,
            ),
            (
                r#"(pathname-match-p "a/" (make-pathname :directory '(:relative)))"#,
                "NIL",
            ),
            (
                r#"(pathname-match-p "a/" (make-pathname :directory nil))"#,
                "T",
            ),
            (
                "(pathname-match-p (make-pathname :directory '(:relative)) (make-pathname :directory '(:relative)))",
                "T",
            ),
            (
                r#"(namestring (merge-pathnames (make-pathname :directory '(:relative) :name "x") "/a/b.c"))"#,
                r#""/a/x.c""#,
            ),
            (
                r#"(namestring (merge-pathnames (make-pathname :directory '(:relative) :name "x") "a/b.c"))"#,
                r#""a/x.c""#,
            ),
            (
                r#"(namestring (merge-pathnames "x" (make-pathname :directory '(:relative) :name "b")))"#,
                r#""./x""#,
            ),
            (
                r#"(namestring (make-pathname :directory '(:relative) :defaults "/a/b.c"))"#,
                r#""./b.c""#,
            ),
            (
                r#"(namestring (make-pathname :directory '(:relative "s") :defaults "/a/b.c"))"#,
                r#""s/b.c""#,
            ),
            (
                r#"(namestring (make-pathname :directory nil :defaults "/a/b.c"))"#,
                r#""b.c""#,
            ),
            (
                r#"(namestring (merge-pathnames "/x/./y" "/a/b.c"))"#,
                r#""/x/y.c""#,
            ),
            (
                r#"(progn (setf (logical-pathname-translations "HERE") '(("**;*.*" "/a/**/*.*"))) (namestring (make-pathname :directory '(:relative) :defaults (logical-pathname "HERE:;B.C"))))"#,
                r#""HERE:;B.C.NEWEST""#,
            ),
        ],
    );
}

#[test]
fn logical_pathnames_name_files_through_their_translations() {
    check(
        "logical_pathnames_name_files_through_their_translations",
        &[
            (
                r#"(progn (setf (logical-pathname-translations "TT") '(("**;*.*" "{dir}/**/*.*"))) 1)"#,
                "1",
            ),
            (
                r#"(namestring (translate-logical-pathname "TT:A;B.C"))"#,
                r#""{dir}/a/b.c""#,
            ),
            (
                r#"(typep (pathname "TT:A;B.C") (find-class 'logical-pathname))"#,
                "T",
            ),
            (
                r#"(namestring (make-pathname :name "Z" :defaults (logical-pathname "TT:A;B.C")))"#,
                r#""TT:A;Z.C.NEWEST""#,
            ),
            (
                r#"(let ((p (merge-pathnames "TT:Q" "TT:A;B.C"))) (list (pathname-name p) (pathname-type p)))"#,
                r#"("Q" "C")"#,
            ),
            (
                r#"(with-open-file (s "TT:FILE" :direction :output) (write-string "abc" s))"#,
                r#""abc""#,
            ),
            (
                r#"(let ((s (open "TT:FILE" :direction :probe))) (list (namestring s) (typep s 'file-stream) (open-stream-p s) (typep (pathname s) 'logical-pathname) (namestring (logical-pathname s))))"#,
                r#"("TT:FILE" T NIL T "TT:FILE")"#,
            ),
            (r#"(fails (logical-pathname "TT"))"#, "T"),
            (
                r#"(fails (logical-pathname (make-string-input-stream "")))"#,
                "T",
            ),
        ],
    );
}

#[test]
fn file_operations_report_the_pathname_they_failed_on() {
    check(
        "file_operations_report_the_pathname_they_failed_on",
        &[
            (r#"(probe-file "/a/*.c")"#, r#"(:FILE "/a/*.c")"#),
            (r#"(probe-file "{dir}/none")"#, "NIL"),
            (r#"(truename "{dir}/none/x")"#, r#"(:FILE "{dir}/none/x")"#),
            (
                r#"(delete-file "{dir}/none/x")"#,
                r#"(:FILE "{dir}/none/x")"#,
            ),
            (
                r#"(file-write-date "{dir}/none/x")"#,
                r#"(:FILE "{dir}/none/x")"#,
            ),
            (
                r#"(rename-file "{dir}/none/x" "y")"#,
                r#"(:FILE "{dir}/none/x")"#,
            ),
            (
                r#"(fails (directory (make-pathname :directory '(:absolute :wild-inferiors :up) :name "x")))"#,
                "T",
            ),
            (r#"(directory "{dir}/none/*" :foo 1)"#, ":PROGRAM"),
            (
                r#"(directory "{dir}/none/*" :foo 1 :allow-other-keys t)"#,
                "NIL",
            ),
            (r#"(open "{dir}/none/x")"#, r#"(:FILE "{dir}/none/x")"#),
            (r#"(open "{dir}/none/x" :if-does-not-exist nil)"#, "NIL"),
            (
                r#"(open "{dir}/none/x" :direction :output)"#,
                r#"(:FILE "{dir}/none/x")"#,
            ),
            (
                r#"(open "{dir}/none/*" :direction :output)"#,
                r#"(:FILE "{dir}/none/*")"#,
            ),
            (
                r#"(open "{dir}/none" :direction :output :if-exists :append)"#,
                r#"(:FILE "{dir}/none")"#,
            ),
            (
                r#"(open "{dir}/none" :direction :io :if-exists :overwrite)"#,
                r#"(:FILE "{dir}/none")"#,
            ),
        ],
    );
}

#[test]
fn a_stream_names_the_opened_file_whatever_the_defaults_are() {
    check(
        "a_stream_names_the_opened_file_whatever_the_defaults_are",
        &[
            (
                r#"(progn (ensure-directories-exist "{dir}/sub/sub/") (close (open "{dir}/sub/sub/x" :direction :output)))"#,
                "T",
            ),
            (
                r#"(let ((*default-pathname-defaults* (pathname "{up}/sub/"))) (let ((s (open "x" :direction :output))) (close s) (list (equal (namestring (truename s)) (namestring (truename "{dir}/sub/x"))) (delete-file s) (probe-file "{dir}/sub/x") (pathnamep (probe-file "{dir}/sub/sub/x")))))"#,
                "(T T NIL T)",
            ),
            (
                r#"(let ((*default-pathname-defaults* (pathname "{up}/sub/"))) (let ((s (open "x" :direction :output))) (close s) (rename-file s "y") (list (pathnamep (probe-file "{dir}/sub/y")) (pathnamep (probe-file "{dir}/sub/sub/x")))))"#,
                "(T T)",
            ),
            (
                r#"(let ((s (let ((*default-pathname-defaults* (pathname "{up}/sub/"))) (open "z" :direction :output)))) (close s) (let ((*default-pathname-defaults* (pathname "{dir}/"))) (equal (namestring (truename s)) (namestring (truename "{dir}/sub/z")))))"#,
                "T",
            ),
            (
                r#"(let ((s (open "{up}/sub/w" :direction :output))) (close s) (let ((*default-pathname-defaults* (pathname "{dir}/"))) (equal (namestring (truename s)) (namestring (truename "{dir}/sub/w")))))"#,
                "T",
            ),
            (
                r#"(progn (setf (logical-pathname-translations "REL") '(("*.*" "{up}/sub/*.*"))) (let ((s (open "REL:L" :direction :output))) (close s) (let ((*default-pathname-defaults* (pathname "{dir}/"))) (equal (namestring (truename s)) (namestring (truename "{dir}/sub/l"))))))"#,
                "T",
            ),
        ],
    );
}

#[test]
fn a_new_name_completes_the_old_one() {
    check(
        "a_new_name_completes_the_old_one",
        &[
            (
                r#"(progn (ensure-directories-exist "{dir}/old/") (close (open "{dir}/old/x" :direction :output)))"#,
                "T",
            ),
            (
                r#"(let ((root (namestring (truename "{dir}/")))) (multiple-value-bind (new old true) (rename-file "{dir}/old" "new") (list (equal (namestring new) (concatenate 'string root "new")) (equal (namestring old) (concatenate 'string root "old/")) (equal (namestring true) (concatenate 'string root "new/")) (pathnamep (probe-file "{dir}/new/x")))))"#,
                "(T T T T)",
            ),
            (
                r#"(progn (rename-file "{dir}/new/" "again") (pathnamep (probe-file "{dir}/again/x")))"#,
                "T",
            ),
            (
                r#"(progn (rename-file "{dir}/again" "last/") (pathnamep (probe-file "{dir}/last/x")))"#,
                "T",
            ),
            (
                r#"(rename-file "{dir}/last" "last/in")"#,
                r#"(:FILE "{dir}/last")"#,
            ),
            (
                r#"(progn (rename-file "{dir}/last/x" "{dir}/last/f.txt") (rename-file "{dir}/last/f.txt" "g") (pathnamep (probe-file "{dir}/last/g.txt")))"#,
                "T",
            ),
            (
                r#"(progn (rename-file "{dir}/last/g.txt" "{dir}/") (pathnamep (probe-file "{dir}/g.txt")))"#,
                "T",
            ),
            (r#"(rename-file "{dir}/g.txt" "*")"#, r#"(:FILE "*")"#),
            (
                r#"(rename-file "{dir}/g.txt" "{dir}/*/h")"#,
                r#"(:FILE "{dir}/*/h")"#,
            ),
            (r#"(pathnamep (probe-file "{dir}/g.txt"))"#, "T"),
        ],
    );
}

#[test]
fn open_follows_its_options_and_streams_keep_their_pathname() {
    check(
        "open_follows_its_options_and_streams_keep_their_pathname",
        &[
            (
                "(with-open-file (s *f* :direction :output) (list (equal (namestring s) *f*) (equal (namestring (pathname s)) *f*) (pathnamep (truename s)) (pathnamep (probe-file s))))",
                "(T T T T)",
            ),
            (
                r#"(let ((s (let ((*default-pathname-defaults* (pathname "{dir}/"))) (open "relative" :direction :output)))) (close s) (list (namestring s) (equal (pathname-name (truename s)) "relative") (delete-file s) (probe-file "{dir}/relative")))"#,
                r#"("{dir}/relative" T T NIL)"#,
            ),
            (
                "(open *f* :direction :output :if-exists :error)",
                r#"(:FILE "{dir}/file")"#,
            ),
            ("(open *f* :direction :output :if-exists nil)", "NIL"),
            ("(open *f* :bogus 1)", ":PROGRAM"),
            ("(open *f* :direction)", ":PROGRAM"),
            ("(close (open *f* :bogus 1 :allow-other-keys t))", "T"),
            (
                r#"(with-open-file (s *f* :direction :output :if-exists :rename-and-delete) (write-string "abc" s))"#,
                r#""abc""#,
            ),
            (
                r#"(with-open-file (s *f* :direction :output :if-exists :append) (write-string "def" s) (file-position s))"#,
                "6",
            ),
            (
                r#"(with-open-file (s *f* :direction :io :if-exists :append) (write-string "g" s) (file-length s))"#,
                "7",
            ),
            (
                "(with-open-file (s *f*) (values (read-line s)))",
                r#""abcdefg""#,
            ),
            (
                r#"(list (fails (open *f* :direction (make-symbol "OUTPUT") :if-exists :supersede)) (fails (open *f* :direction :output :if-exists (make-symbol "SUPERSEDE"))) (fails (open *f* :if-does-not-exist (make-symbol "CREATE"))) (with-open-file (s *f*) (read-line s)))"#,
                r#"(T T T "abcdefg")"#,
            ),
            (
                "(with-open-file (s *f*) (setf (symbol-value '*y*) s) (equal (namestring (make-synonym-stream '*y*)) *f*))",
                "T",
            ),
            (
                "(let ((s (open *f*))) (close s) (list (typep s 'file-stream) (equal (namestring s) *f*)))",
                "(T T)",
            ),
            (
                r#"(let ((s (make-string-input-stream "a"))) (close s) (list (typep s 'string-stream) (open-stream-p s)))"#,
                "(T NIL)",
            ),
            (
                r#"(let ((s (make-two-way-stream (make-string-input-stream "a") (make-string-output-stream)))) (close s) (typep s 'two-way-stream))"#,
                "T",
            ),
        ],
    );
}

#[test]
fn binary_files_round_trip_integers_of_any_width() {
    check(
        "binary_files_round_trip_integers_of_any_width",
        &[
            ("(trip 'bit '(0 1 1 0))", "(T 4 4)"),
            ("(trip '(unsigned-byte 8) '(0 255))", "(T 2 2)"),
            ("(trip '(unsigned-byte 1) '(0 1))", "(T 2 2)"),
            ("(trip '(unsigned-byte 13) '(0 8191))", "(T 2 2)"),
            (
                "(trip '(unsigned-byte 64) '(0 18446744073709551615))",
                "(T 2 2)",
            ),
            (
                "(trip '(unsigned-byte 200) (list 0 (1- (expt 2 200))))",
                "(T 2 2)",
            ),
            ("(trip '(signed-byte 8) '(-128 127))", "(T 2 2)"),
            ("(trip '(signed-byte 16) '(-32768 32767 -1))", "(T 3 3)"),
            (
                "(trip '(signed-byte 100) (list (- (expt 2 99)) (1- (expt 2 99)) -1 0))",
                "(T 4 4)",
            ),
            ("(trip '(signed-byte 1) '(-1 0))", "(T 2 2)"),
            ("(trip '(mod 1000) '(0 999))", "(T 2 2)"),
            ("(trip '(integer 0 1000) '(0 1000))", "(T 2 2)"),
            ("(trip '(integer -5 (300)) '(-5 299))", "(T 2 2)"),
            ("(trip '(integer (-5) *) '(-4 1000000000000))", "(T 2 2)"),
            (
                "(trip '(integer -100000000000000000000 1) '(-100000000000000000000 1))",
                "(T 2 2)",
            ),
            ("(trip 'signed-byte '(-128 127))", "(T 2 2)"),
            ("(trip 'unsigned-byte '(0 255))", "(T 2 2)"),
            ("(trip '(unsigned-byte *) '(0 255))", "(T 2 2)"),
            ("(trip 'fixnum '(-4611686018427387904))", "(T 1 1)"),
            (
                "(trip '(or (unsigned-byte 8) (signed-byte 16)) '(-300 255))",
                "(T 2 2)",
            ),
            ("(trip '(or) '(1))", "(T 1 1)"),
            ("(trip '(member 1 2) '(1 2))", "(T 2 2)"),
            (
                "(trip '(integer 0 (18446744073709551616)) '(18446744073709551615))",
                "(T 1 1)",
            ),
            (
                "(trip '(integer 0 (18446744073709551616)) '(18446744073709551616))",
                "(:TYPE 18446744073709551616 (INTEGER 0 (18446744073709551616)))",
            ),
            (
                "(trip '(integer (-9223372036854775809) 0) '(-9223372036854775808))",
                "(T 1 1)",
            ),
            (
                "(with-open-file (s *f* :element-type '(unsigned-byte 8)) (file-length s))",
                "8",
            ),
            (
                "(trip '(mod 18446744073709551616) '(18446744073709551615))",
                "(T 1 1)",
            ),
            (
                "(with-open-file (s *f* :element-type '(unsigned-byte 8)) (file-length s))",
                "8",
            ),
            (
                "(progn (deftype sixteen () '(unsigned-byte 16)) (trip 'sixteen '(0 65535)))",
                "(T 2 2)",
            ),
            (
                "(trip '(or sixteen (unsigned-byte 8)) '(0 65535))",
                "(T 2 2)",
            ),
            (
                "(trip '(and (unsigned-byte 16) (satisfies integerp)) '(0 65535))",
                "(T 2 2)",
            ),
            ("(trip '(and) '(1))", "(T 1 1)"),
            (
                r#"(progn (deftype broken () (error "no")) (fails (trip 'broken '(0))))"#,
                "T",
            ),
            ("(fails (trip '(mod) '(0)))", "T"),
            ("(fails (trip '(mod -1) '(0)))", "T"),
            ("(fails (trip '(unsigned-byte 0) '(0)))", "T"),
            ("(fails (trip '(unsigned-byte x) '(0)))", "T"),
            ("(fails (trip '(mod 0) '(0)))", "T"),
            (
                "(trip '(unsigned-byte 8) '(256))",
                "(:TYPE 256 (UNSIGNED-BYTE 8))",
            ),
            (
                "(trip '(unsigned-byte 8) '(-1))",
                "(:TYPE -1 (UNSIGNED-BYTE 8))",
            ),
            (
                "(trip '(unsigned-byte 8) '(a))",
                "(:TYPE A (UNSIGNED-BYTE 8))",
            ),
        ],
    );
}

#[test]
fn positions_and_partial_elements_count_whole_elements() {
    check(
        "positions_and_partial_elements_count_whole_elements",
        &[
            ("(trip '(unsigned-byte 16) '(1 2 3))", "(T 3 3)"),
            (
                "(with-open-file (s *f* :element-type '(unsigned-byte 16)) (list (file-position s 1) (read-byte s) (file-position s) (file-position s :end) (read-byte s nil :eof) (file-position s :start)))",
                "(1 2 2 3 :EOF 0)",
            ),
            (
                "(with-open-file (s *f* :direction :io :if-exists :overwrite :element-type '(unsigned-byte 16)) (list (fails (file-position s (expt 2 61))) (file-position s)))",
                "(T 0)",
            ),
            ("(trip '(unsigned-byte 8) '(1 2 3))", "(T 3 3)"),
            (
                "(with-open-file (s *f* :element-type '(unsigned-byte 16)) (list (read-byte s) (read-byte s nil :eof)))",
                "(513 :EOF)",
            ),
            (
                "(with-open-file (s *f* :element-type '(or character (unsigned-byte 8))) (char-code (read-char s)))",
                "1",
            ),
            (
                "(with-open-file (s *f* :direction :io :if-exists :overwrite :element-type '(signed-byte 16)) (write-byte -2 s) (file-position s 0) (read-byte s))",
                "-2",
            ),
            (
                "(with-open-file (s *f* :direction :output :if-exists :supersede :element-type '(unsigned-byte 100)) (= (expt 2 90) (write-byte (expt 2 90) (make-broadcast-stream s))))",
                "T",
            ),
            (
                r#"(with-open-file (i *f* :element-type '(unsigned-byte 100)) (with-open-file (o "{dir}/copy" :direction :output :element-type '(unsigned-byte 100)) (= (expt 2 90) (read-byte (make-echo-stream i o)))))"#,
                "T",
            ),
            (
                r#"(with-open-file (s "{dir}/copy" :element-type '(unsigned-byte 100)) (list (file-length s) (= (expt 2 90) (read-byte s))))"#,
                "(1 T)",
            ),
            (
                "(with-open-file (s *f* :direction :output :if-exists :supersede :element-type '(unsigned-byte 100)) (length (write-sequence (vector 0 (expt 2 80)) s)))",
                "2",
            ),
            (
                "(with-open-file (s *f* :element-type '(unsigned-byte 100)) (let ((r (vector nil nil nil))) (list (read-sequence r s) (= (aref r 1) (expt 2 80)) (aref r 2))))",
                "(2 T NIL)",
            ),
        ],
    );
}

#[test]
fn stream_arguments_are_checked_before_they_are_used() {
    check(
        "stream_arguments_are_checked_before_they_are_used",
        &[
            ("(read-byte)", ":PROGRAM"),
            ("(write-byte 1)", ":PROGRAM"),
            (r#"(write-sequence "a")"#, ":PROGRAM"),
            ("(read-char nil nil nil nil nil)", ":PROGRAM"),
            ("(read-byte 3)", "(:TYPE 3 STREAM)"),
            ("(read-char 3)", "(:TYPE 3 STREAM)"),
            (
                "(write-byte 300 *standard-output*)",
                "(:TYPE 300 (INTEGER 0 255))",
            ),
            (
                "(write-sequence 3 (make-string-output-stream))",
                "(:TYPE 3 SEQUENCE)",
            ),
            (
                r#"(write-sequence "abc" (make-string-output-stream) :start 4)"#,
                "(:TYPE 4 (INTEGER 0 3))",
            ),
            (
                r#"(write-sequence "abc" (make-string-output-stream) :start 2 :end 1)"#,
                "(:TYPE 2 (INTEGER 0 1))",
            ),
            (
                r#"(write-sequence "abc" (make-string-output-stream) :start 'a)"#,
                "(:TYPE A (INTEGER 0 3))",
            ),
            (
                "(blames (make-array '(2 2)) (write-sequence s (make-string-output-stream)))",
                "(T SEQUENCE)",
            ),
            (
                r#"(read-sequence 3 (make-string-input-stream "a"))"#,
                "(:TYPE 3 SEQUENCE)",
            ),
            ("(read-sequence (list 1) 3)", "(:TYPE 3 STREAM)"),
            (
                "(write-string 'a (make-string-output-stream))",
                "(:TYPE A STRING)",
            ),
            ("(make-string-input-stream 3)", "(:TYPE 3 STRING)"),
            (r#"(make-string-input-stream "abc" 1 2 3)"#, ":PROGRAM"),
            (
                r#"(values (read-line (make-string-input-stream "abcd" 1 nil)))"#,
                r#""bcd""#,
            ),
            (
                r#"(make-string-input-stream "abc" 4)"#,
                "(:TYPE 4 (INTEGER 0 3))",
            ),
            (
                "(get-output-stream-string (make-string-output-stream :element-type 'base-char))",
                r#""""#,
            ),
            ("(make-string-output-stream :foo 1)", ":PROGRAM"),
            (
                "(get-output-stream-string (make-string-output-stream :foo 1 :allow-other-keys t))",
                r#""""#,
            ),
            ("(make-string-output-stream :element-type)", ":PROGRAM"),
            ("(make-string-output-stream 3 4)", ":PROGRAM"),
            (
                "(list (caught (input-stream-p 1)) (caught (output-stream-p 1)) (caught (interactive-stream-p 1)) (caught (stream-element-type 1)) (caught (stream-external-format 1)) (caught (finish-output 1)) (caught (force-output 1)) (caught (clear-output 1)) (caught (terpri 1)))",
                "((:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM) (:TYPE 1 STREAM))",
            ),
            (
                "(let ((s (make-condition 'error))) (list (fails (read-char s)) (fails (open-stream-p s)) (fails (clear-input s)) (fails (close s))))",
                "(T T T T)",
            ),
        ],
    );
}

#[test]
fn composite_streams_name_the_stream_they_reject() {
    check(
        "composite_streams_name_the_stream_they_reject",
        &[
            (
                "(blames *standard-output* (get-output-stream-string s))",
                "(T STRING-STREAM)",
            ),
            ("(make-synonym-stream 3)", "(:TYPE 3 SYMBOL)"),
            (
                "(make-two-way-stream 3 *standard-output*)",
                "(:TYPE 3 STREAM)",
            ),
            (
                "(blames (make-string-output-stream) (make-two-way-stream s s))",
                "(T (SATISFIES INPUT-STREAM-P))",
            ),
            (
                r#"(blames (make-string-input-stream "") (make-broadcast-stream s))"#,
                "(T (SATISFIES OUTPUT-STREAM-P))",
            ),
            ("(broadcast-stream-streams 3)", "(:TYPE 3 STREAM)"),
            (
                r#"(blames (make-string-input-stream "") (echo-stream-input-stream s))"#,
                "(T ECHO-STREAM)",
            ),
            ("(file-length 3)", "(:TYPE 3 STREAM)"),
            (
                r#"(blames (make-string-input-stream "") (file-length s))"#,
                "(T FILE-STREAM)",
            ),
            ("(file-length (make-broadcast-stream))", "0"),
        ],
    );
}
