"""What NCL cannot do in a patched library signals an error there.

Needs a built NCL and the cache of `load.py fetch`, named by the `NCL` and
`LIBRARY_CACHE` environment variables.
"""

import os
import pathlib
import tempfile
import unittest

from test_library_load import load

NCL = os.environ.get("NCL")
CACHE = os.environ.get("LIBRARY_CACHE")

# Each form, and the condition type or report text its error must carry.
UNSUPPORTED = {
    "trivial-garbage": [
        ("(tg:finalize (list 1) (lambda ()))", "Finalizers are not available in NCL"),
        ("(tg:cancel-finalization (list 1))", "Finalizers are not available in NCL"),
    ],
    "bordeaux-threads": [
        *((form, "bt2:not-implemented") for form in (
            "(bt2:make-thread (lambda ()))",
            "(bt2:current-thread)",
            "(bt2:all-threads)",
            "(bt2:thread-yield)",
            "(bt2:make-condition-variable)",
            "(bt2:make-semaphore)",
            "(bt2:make-atomic-integer)",
            "(bt2:with-timeout (1) t)",
        )),
        *((form, "bt::bordeaux-mp-condition") for form in (
            "(bt:make-thread (lambda ()))",
            "(bt:current-thread)",
            "(bt:all-threads)",
            "(bt:thread-yield)",
            "(bt:make-condition-variable)",
            "(bt:make-semaphore)",
            "(bt:with-timeout (1) t)",
        )),
    ],
    "cffi": [(form, "does not support") for form in (
        '(cffi:foreign-funcall "getpid" :int)',
        "(cffi:foreign-alloc :int)",
        '(cffi:load-foreign-library "libc.so.6")',
        '(cffi:foreign-symbol-pointer "getpid")',
        "(cffi:defcallback probe :int () 0)",
        "(cffi:with-pointer-to-vector-data (p (cffi:make-shareable-byte-vector 1)) p)",
    )],
    "static-vectors": [(form, "not supported") for form in (
        "(static-vectors:make-static-vector 8)",
        "(static-vectors:static-vector-pointer (make-array 1))",
        "(static-vectors:free-static-vector (make-array 1))",
    )],
    # usocket is not patched: the error is the undefined backend function.
    "usocket": [('(usocket:socket-connect "127.0.0.1" 1)', "SOCKET-CONNECT-INTERNAL")],
    "trivial-gray-streams": [],
    "closer-mop": [(f"(c2mop:{call})", name) for call, name in (
        ("finalize-inheritance (find-class 'integer)", "FINALIZE-INHERITANCE"),
        ("validate-superclass (find-class 'integer) (find-class 'number)", "VALIDATE-SUPERCLASS"),
        ("ensure-class 'probe", "ENSURE-CLASS"),
        ("compute-slots (find-class 'integer)", "COMPUTE-SLOTS"),
        ("generic-function-methods #'car", "GENERIC-FUNCTION-METHODS"),
        ("intern-eql-specializer 1", "INTERN-EQL-SPECIALIZER"),
        ("ensure-method #'car '(lambda (a b) a b)", "GENERIC-FUNCTION-NAME"),
        ("subclassp 'integer 'number", "cl::type-error"),
    )],
    "cl-fad": [],
}

# Forms that must be true, so that an error above is not a library that is broken.
SUPPORTED = {
    "trivial-garbage": [
        "(let ((x (list 1))) (eq x (tg:weak-pointer-value (tg:make-weak-pointer x))))",
        "(eq :key (tg:hash-table-weakness (tg:make-weak-hash-table :weakness :key)))",
    ],
    "bordeaux-threads": [
        "(not (or bt2:+supports-threads-p+ bt:*supports-threads-p*))",
        "(let ((l (bt2:make-lock))) (and (bt2:acquire-lock l)"
        " (not (bt2:acquire-lock l :wait nil))))",
        "(let ((l (bt:make-lock))) (and (bt:acquire-lock l)"
        " (not (bt:acquire-lock l nil))))",
        "(let ((l (bt2:make-recursive-lock))) (and (bt2:acquire-recursive-lock l)"
        " (bt2:acquire-recursive-lock l)))",
    ],
    "cffi": [
        "(= 8 (cffi:foreign-type-size :pointer))",
        "(not (cffi:pointerp 0))",
    ],
    "static-vectors": [],
    "usocket": [],
    "closer-mop": [
        "(c2mop:classp (find-class 'integer))",
        "(not (c2mop:classp 1))",
        "(eq (find-class 'integer) (c2mop:ensure-finalized (find-class 'integer)))",
        "(equal '(a) (c2mop:required-args '(a &rest b)))",
        "(equal '(:name x) (c2mop:fix-slot-initargs '(:name x)))",
    ],
    "cl-fad": [
        '(stringp (cl-fad::getenv "PATH"))',
        '(null (cl-fad::getenv "NCL_TEST_UNSET_VARIABLE"))',
    ],
    "trivial-gray-streams": [
        "(progn (defclass gray-read-probe "
        "(trivial-gray-streams:fundamental-character-input-stream) ()) "
        "(defmethod trivial-gray-streams:stream-read-sequence "
        "((stream gray-read-probe) sequence start end &key) "
        "(declare (ignore stream)) "
        "(setf (aref sequence start) #\\x (aref sequence (+ start 1)) #\\y) end) "
        "(let* ((stream (make-instance 'gray-read-probe)) "
        "(buffer (make-string 4 :initial-element #\\_))) "
        "(and (= (read-sequence buffer stream :start 1 :end 3) 3) "
        "(string= buffer \"_xy_\"))))",
        "(progn (defclass gray-write-probe "
        "(trivial-gray-streams:fundamental-character-output-stream) "
        "((written :initform nil :accessor gray-probe-written))) "
        "(defmethod trivial-gray-streams:stream-write-sequence "
        "((stream gray-write-probe) sequence start end &key) "
        "(setf (gray-probe-written stream) (subseq sequence start end)) sequence) "
        "(let* ((stream (make-instance 'gray-write-probe)) (source \"abcd\")) "
        "(and (eq (write-sequence source stream :start 1 :end 3) source) "
        "(string= (gray-probe-written stream) \"bc\"))))",
        "(progn (defclass gray-file-position-probe "
        "(trivial-gray-streams:fundamental-character-input-stream) "
        "((position :initform 7 :accessor gray-probe-position))) "
        "(defmethod trivial-gray-streams:stream-file-position "
        "((stream gray-file-position-probe)) (gray-probe-position stream)) "
        "(defmethod (setf trivial-gray-streams:stream-file-position) "
        "(position (stream gray-file-position-probe)) "
        "(setf (gray-probe-position stream) position) t) "
        "(let ((stream (make-instance 'gray-file-position-probe))) "
        "(and (= (file-position stream) 7) (file-position stream 2) "
        "(= (file-position stream) 2))))",
    ],
}


def quoted(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


@unittest.skipUnless(NCL and CACHE, "NCL and LIBRARY_CACHE are not set")
class Unsupported(unittest.TestCase):
    def check(self, library):
        with tempfile.TemporaryDirectory() as tree:
            asdf, registry = load.unpack(
                pathlib.Path(CACHE).resolve(), load.manifest(), pathlib.Path(tree))
            prelude = (f"(load {load.lisp_string(asdf)}) "
                       f'(funcall (find-symbol "LOAD-SYSTEM" "ASDF") :{library})')

            def run(body):
                # The library's packages do not exist when NCL reads --eval.
                return load.evaluate(
                    pathlib.Path(NCL).resolve(), f"(progn {prelude} {body})", registry, 300)

            loaded, _ = run("t")
            if loaded["status"] != "passed":
                self.skipTest(f"NCL cannot load {library}: {loaded['detail']}")
            for form, expected in UNSUPPORTED[library]:
                if "::" in expected or expected.startswith("bt2:"):
                    test = f"(typep c (read-from-string {quoted(expected)}))"
                else:
                    test = f"(search {quoted(expected)} (princ-to-string c))"
                body = (f"(print (handler-case (progn (eval (read-from-string {quoted(form)}))"
                        f' "RETURNED") (error (c) (if {test} "UNSUPPORTED" "OTHER"))))')
                with self.subTest(form=form):
                    result, output = run(body)
                    self.assertEqual(result["status"], "passed", result["detail"])
                    self.assertIn('"UNSUPPORTED"', output)
            for form in SUPPORTED[library]:
                body = f'(print (if (eval (read-from-string {quoted(form)})) "YES" "NO"))'
                with self.subTest(form=form):
                    result, output = run(body)
                    self.assertEqual(result["status"], "passed", result["detail"])
                    self.assertIn('"YES"', output)

    def test_trivial_garbage(self):
        self.check("trivial-garbage")

    def test_bordeaux_threads(self):
        self.check("bordeaux-threads")

    def test_cffi(self):
        self.check("cffi")

    def test_static_vectors(self):
        self.check("static-vectors")

    def test_usocket(self):
        self.check("usocket")

    def test_closer_mop(self):
        self.check("closer-mop")

    def test_cl_fad(self):
        self.check("cl-fad")
        with tempfile.TemporaryDirectory() as tree:
            tree = pathlib.Path(tree)
            asdf, registry = load.unpack(
                pathlib.Path(CACHE).resolve(), load.manifest(), tree)
            prelude = (f"(load {load.lisp_string(asdf)}) "
                       '(funcall (find-symbol "LOAD-SYSTEM" "ASDF") :cl-fad)')

            def run(body):
                return load.evaluate(
                    pathlib.Path(NCL).resolve(), f"(progn {prelude} {body})", registry, 300)

            loaded, _ = run("t")
            if loaded["status"] != "passed":
                self.skipTest(f"NCL cannot load cl-fad: {loaded['detail']}")

            root = tree / "listing"
            nested = root / "nested"
            nested.mkdir(parents=True)
            (root / "extensionless").write_text("one")
            (root / "file.txt").write_text("two")
            (nested / "child").write_text("three")
            expected_entries = [str(root / "extensionless"), str(root / "file.txt"),
                                str(nested) + os.sep]
            expected_files = [str(root / "extensionless"), str(root / "file.txt"),
                              str(nested / "child")]
            root_name = quoted(str(root))
            file_name = quoted(str(root / "file.txt"))
            missing_name = quoted(str(root / "missing"))
            entries = " ".join(quoted(name) for name in expected_entries)
            files = " ".join(quoted(name) for name in expected_files)
            form = (
                f"(let* ((root {root_name}) (file {file_name}) "
                f"(entries (mapcar #'namestring (cl-fad:list-directory root)))) "
                f"(and (equal (sort entries #'string<) "
                f"(sort (list {entries}) #'string<)) "
                f"(string= (namestring (cl-fad:file-exists-p file)) "
                f"(namestring (truename file))) "
                f"(null (cl-fad:file-exists-p {missing_name})) "
                f"(let ((directory (cl-fad:directory-exists-p root))) "
                f"(and directory (cl-fad:directory-pathname-p directory) "
                f"(string= (namestring directory) "
                f"(namestring (cl-fad:pathname-as-directory (truename root)))))) "
                f"(let ((seen nil)) "
                f"(cl-fad:walk-directory root (lambda (path) "
                f"(push (namestring path) seen))) "
                f"(equal (sort seen #'string<) (sort (list {files}) #'string<)))))")
            body = f'(print (if {form} "YES" "NO"))'
            result, output = run(f'(eval (read-from-string {quoted(body)}))')
            self.assertEqual(result["status"], "passed", result["detail"])
            self.assertIn('"YES"', output)

            delete_root = tree / "delete-me"
            (delete_root / "nested").mkdir(parents=True)
            (delete_root / "nested" / "child").write_text("four")
            outside = tree / "outside"
            outside.mkdir()
            outside_file = outside / "keep"
            outside_file.write_text("five")
            os.symlink(outside, delete_root / "escape", target_is_directory=True)
            deleted = quoted(str(delete_root))
            body = (f'(print (if (progn (cl-fad:delete-directory-and-files {deleted}) '
                    f'(null (probe-file {deleted}))) "YES" "NO"))')
            result, output = run(f'(eval (read-from-string {quoted(body)}))')
            self.assertEqual(result["status"], "passed", result["detail"])
            self.assertIn('"YES"', output)
            self.assertEqual(outside_file.read_text(), "five")

    def test_cl_fad_delete_through_ancestor_link(self):
        with tempfile.TemporaryDirectory() as tree:
            tree = pathlib.Path(tree)
            asdf, registry = load.unpack(
                pathlib.Path(CACHE).resolve(), load.manifest(), tree)
            real_parent = tree / "real-parent"
            real_parent.mkdir()
            ancestor_link = tree / "ancestor-link"
            os.symlink(real_parent, ancestor_link, target_is_directory=True)
            through_link = ancestor_link / "delete-through-link"
            (through_link / "nested").mkdir(parents=True)
            (through_link / "nested" / "child").write_text("inside")
            deleted = quoted(str(through_link))
            form = (f'(progn (cl-fad:delete-directory-and-files {deleted}) '
                    f'(null (probe-file {deleted})))')
            body = f'(print (if (eval (read-from-string {quoted(form)})) "YES" "NO"))'
            prelude = (f"(load {load.lisp_string(asdf)}) "
                       '(funcall (find-symbol "LOAD-SYSTEM" "ASDF") :cl-fad)')
            result, output = load.evaluate(
                pathlib.Path(NCL).resolve(), f"(progn {prelude} {body})", registry, 300)
            self.assertEqual(result["status"], "passed", result["detail"])
            self.assertIn('"YES"', output)
            self.assertFalse((real_parent / "delete-through-link").exists())
            self.assertTrue(ancestor_link.is_symlink())
            self.assertTrue(real_parent.is_dir())

    def test_cl_fad_delete_symlinks(self):
        with tempfile.TemporaryDirectory() as tree:
            tree = pathlib.Path(tree)
            asdf, registry = load.unpack(
                pathlib.Path(CACHE).resolve(), load.manifest(), tree)
            target = tree / "target"
            target.mkdir()
            keep = target / "keep"
            keep.write_text("untouched")
            root_link = tree / "root-link"
            os.symlink(target, root_link, target_is_directory=True)
            delete_root = tree / "delete-root"
            delete_root.mkdir()
            (delete_root / "a*b?c").write_text("inside")
            child_link = delete_root / "child-link"
            os.symlink(target, child_link, target_is_directory=True)
            root_name = quoted(str(root_link))
            directory_name = quoted(str(delete_root))
            form = (f'(progn (cl-fad:delete-directory-and-files {root_name}) '
                    f'(cl-fad:delete-directory-and-files {directory_name}) '
                    f'(and (null (probe-file {root_name})) '
                    f'(null (probe-file {directory_name}))))')
            body = f'(print (if (eval (read-from-string {quoted(form)})) "YES" "NO"))'
            prelude = (f"(load {load.lisp_string(asdf)}) "
                       '(funcall (find-symbol "LOAD-SYSTEM" "ASDF") :cl-fad)')
            result, output = load.evaluate(
                pathlib.Path(NCL).resolve(), f"(progn {prelude} {body})", registry, 300)
            self.assertEqual(result["status"], "passed", result["detail"])
            self.assertIn('"YES"', output)
            self.assertFalse(root_link.is_symlink())
            self.assertFalse(delete_root.exists())
            self.assertEqual(keep.read_text(), "untouched")

    def test_cl_fad_delete_missing_and_regular_file(self):
        with tempfile.TemporaryDirectory() as tree:
            tree = pathlib.Path(tree)
            asdf, registry = load.unpack(
                pathlib.Path(CACHE).resolve(), load.manifest(), tree)
            missing = quoted(str(tree / "missing"))
            regular = tree / "regular"
            regular.write_text("keep")
            file_name = quoted(str(regular))
            form = (
                f"(and (null (cl-fad:delete-directory-and-files {missing} "
                f":if-does-not-exist :ignore)) "
                f"(handler-case (progn (cl-fad:delete-directory-and-files {missing}) nil) "
                f"(file-error () t)) "
                f"(handler-case (progn (cl-fad:delete-directory-and-files {file_name} "
                f":if-does-not-exist :ignore) nil) (file-error () t)))")
            body = f'(print (if (eval (read-from-string {quoted(form)})) "YES" "NO"))'
            prelude = (f"(load {load.lisp_string(asdf)}) "
                       '(funcall (find-symbol "LOAD-SYSTEM" "ASDF") :cl-fad)')
            result, output = load.evaluate(
                pathlib.Path(NCL).resolve(), f"(progn {prelude} {body})", registry, 300)
            self.assertEqual(result["status"], "passed", result["detail"])
            self.assertIn('"YES"', output)
            self.assertEqual(regular.read_text(), "keep")

    def test_trivial_gray_streams(self):
        self.check("trivial-gray-streams")


if __name__ == "__main__":
    unittest.main()
