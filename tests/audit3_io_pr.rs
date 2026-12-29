#![expect(clippy::expect_used, reason = "integration tests require the CLI")]
//! Regressions for standard input, readable printing, and FORMAT output position.

fn assert_lisp_true(source: &str, input: &str) {
    let output = std::process::Command::new("python3")
        .args([
            "-I",
            "-c",
            r"import subprocess,sys
r = subprocess.run([sys.argv[1], '--eval', sys.argv[2]], input=sys.argv[3], text=True, capture_output=True, timeout=10)
sys.stdout.write(r.stdout)
sys.stderr.write(r.stderr)
sys.exit(r.returncode)
",
            env!("CARGO_BIN_EXE_ncl"),
            source,
            input,
        ])
        .output()
        .expect("run NCL with bounded input");
    assert!(
        output.status.success() && output.stdout.trim_ascii() == b"T",
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn standard_input_peek_preserves_multibyte_characters() {
    assert_lisp_true(
        r"(and (char= (peek-char) #\é) (char= (peek-char) #\é) (char= (read-char) #\é) (char= (read-char) #\Q))",
        "éQ",
    );
}

#[test]
fn standard_input_listen_sees_peeked_characters() {
    assert_lisp_true(
        r"(and (char= (peek-char) #\é) (listen *standard-input*) (char= (read-char) #\é))",
        "é",
    );
}

#[test]
fn standard_input_clear_discards_a_peeked_character() {
    assert_lisp_true(
        r"(and (char= (peek-char) #\Q) (progn (clear-input) (char= (read-char) #\X)))",
        "QX",
    );
}

#[test]
fn standard_input_listen_does_not_wait_for_input() {
    let output = std::process::Command::new("python3")
        .args([
            "-I",
            "-c",
            r"import subprocess,sys
p = subprocess.Popen([sys.argv[1], '--eval', '(listen *standard-input*)'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
try:
    p.wait(timeout=10)
    out = p.stdout.read()
    sys.stdout.buffer.write(out)
    sys.stderr.buffer.write(p.stderr.read())
    sys.exit(p.returncode)
finally:
    if p.poll() is None:
        p.kill()
        p.wait()
",
            env!("CARGO_BIN_EXE_ncl"),
        ])
        .output()
        .expect("run nonblocking LISTEN");
    assert!(output.status.success());
    assert_eq!(output.stdout.trim_ascii(), b"NIL");
}

#[test]
fn standard_input_unread_replays_the_last_character() {
    assert_lisp_true(
        r"(let ((c (read-char))) (and (char= c #\é) (progn (unread-char c) (char= (read-char) c)) (char= (read-char) #\Q)))",
        "éQ",
    );
}

#[test]
fn standard_input_peek_skips_whitespace_and_unreads_once() {
    assert_lisp_true(
        r"(and (char= (peek-char t) #\😀) (char= (read-char) #\😀) (progn (unread-char #\😀) (handler-case (progn (unread-char #\😀) nil) (error () t))) (char= (read-char) #\😀) (char= (read-char) #\Q))",
        "  😀Q",
    );
}

#[test]
fn non_cl_quote_operators_round_trip_without_abbreviations() {
    assert_lisp_true(
        r"(and (eq (car (read-from-string (write-to-string (list :quote 1)))) :quote) (eq (car (read-from-string (write-to-string (list :function 1)))) :function))",
        "",
    );
}

#[test]
fn package_name_with_spaces_round_trips() {
    assert_lisp_true(
        r#"(let* ((p (make-package "odd name" :use nil)) (s (intern "X" p))) (eq s (read-from-string (write-to-string s))))"#,
        "",
    );
}

#[test]
fn format_fresh_line_uses_existing_string_stream_position() {
    assert_lisp_true(
        r#"(let ((s (make-string-output-stream))) (write-string "x" s) (format s "~&y") (string= (get-output-stream-string s) (format nil "x~%y")))"#,
        "",
    );
}

#[test]
fn format_fresh_line_preserves_existing_line_start() {
    assert_lisp_true(
        r#"(let ((s (make-string-output-stream))) (write-string (format nil "x~%") s) (format s "~&y") (string= (get-output-stream-string s) (format nil "x~%y")))"#,
        "",
    );
}

#[test]
fn format_fresh_line_observes_two_way_output_position() {
    assert_lisp_true(
        r#"(let* ((out (make-string-output-stream)) (in (make-string-input-stream "")) (s (make-two-way-stream in out))) (write-string (format nil "x~%") out) (format s "~&y") (string= (get-output-stream-string out) (format nil "x~%y")))"#,
        "",
    );
}

#[test]
fn format_fresh_line_handles_disagreeing_broadcast_positions() {
    assert_lisp_true(
        r#"(let* ((a (make-string-output-stream)) (b (make-string-output-stream)) (both (make-broadcast-stream a b))) (write-string "x" a) (format both "~&y") (and (string= (get-output-stream-string a) (format nil "x~%y")) (string= (get-output-stream-string b) (format nil "~%y"))))"#,
        "",
    );
}

#[test]
fn format_fresh_line_keeps_initial_stdout_at_line_start() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", r#"(progn (format t "~&x") nil)"#])
        .output()
        .expect("run FORMAT on stdout");
    assert!(output.status.success());
    assert_eq!(output.stdout, b"xNIL\n");
}

#[test]
fn format_fresh_line_keeps_new_file_at_line_start() {
    let directory = std::env::temp_dir().join(format!("ncl-format-file-{}", std::process::id()));
    std::fs::create_dir(&directory).expect("create fixture directory");
    let path = directory.join("output");
    let source = format!(
        r#"(with-open-file (s "{}" :direction :output) (format s "~&x"))"#,
        path.display()
    );
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", &source])
        .output()
        .expect("run FORMAT on file");
    let contents = std::fs::read(&path);
    std::fs::remove_dir_all(&directory).expect("remove fixture directory");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(contents.expect("read output"), b"x");
}
