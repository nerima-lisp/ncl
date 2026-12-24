(defun common-lisp:complement (function)
  (lambda (&rest arguments)
    (not (apply function arguments))))

(defun common-lisp:constantly (value)
  (lambda (&rest arguments)
    (declare (ignore arguments))
    value))

(defmacro common-lisp:with-compilation-unit ((&rest options) &body body)
  `(progn
     ,@(loop for (nil value) on options by #'cddr collect value)
     ,@body))

(defmacro common-lisp:with-slots (slots instance &body body)
  (let ((object (gensym "INSTANCE")))
    `(let ((,object ,instance))
       (symbol-macrolet
           ,(mapcar (lambda (entry)
                      (let ((variable (if (consp entry) (car entry) entry))
                            (slot (if (consp entry) (car (cdr entry)) entry)))
                        (list variable (list 'slot-value object (list 'quote slot)))))
                    slots)
         ,@body))))

(defmacro common-lisp:with-accessors (accessors instance &body body)
  (let ((object (gensym "INSTANCE")))
    `(let ((,object ,instance))
       (symbol-macrolet
           ,(mapcar (lambda (entry)
                      (list (car entry) (list (car (cdr entry)) object)))
                    accessors)
         ,@body))))

(defgeneric common-lisp:describe-object (object stream))

(defmethod common-lisp:describe-object ((object t) stream)
  (format stream "~&~S~%  Type: ~S~%" object (type-of object))
  (when (symbolp object)
    (when (and (boundp object) (not (member object '(nil t))) (not (keywordp object)))
      (format stream "  Value: ~S~%" (symbol-value object)))
    (when (fboundp object)
      (format stream "  Names a ~A.~%"
              (cond ((special-operator-p object) "special operator")
                    ((macro-function object) "macro")
                    (t "function"))))))

(defun common-lisp:describe (object &optional stream)
  (common-lisp:describe-object object
                               (case stream
                                 ((nil) *standard-output*)
                                 ((t) *terminal-io*)
                                 (t stream)))
  (values))

(defun common-lisp:inspect (object)
  (common-lisp:describe object))

(defun common-lisp:disassemble (function)
  (format t "~&~S~%  The instruction listing is not available.~%"
          (cond ((functionp function) function)
                ((typep function '(cons (eql lambda))) (compile nil function))
                ((typep function '(or symbol (cons (eql setf) (cons symbol null))))
                 (or (and (symbolp function) (macro-function function))
                     (fdefinition function)))
                (t (error 'type-error
                          :datum function
                          :expected-type '(or function symbol (cons (eql lambda))
                                              (cons (eql setf) (cons symbol null)))))))
  nil)

(defun common-lisp:room (&optional (detail :default))
  (format t "~&Bytes allocated since the last collection: ~D~%"
          (ncl-gc:bytes-consed-since-gc))
  (when detail
    (format t "Collections: ~D~%" (ncl-gc:gc-count)))
  (values))

(defun common-lisp:ed (&optional target)
  (declare (ignore target))
  (error "This Lisp has no resident editor."))

(let ((file nil) (input nil) (output nil))
  (defun common-lisp:dribble (&optional pathname)
    (cond ((and pathname file) (error "DRIBBLE is already recording."))
          (pathname
           (setq file (open pathname :direction :output
                                     :if-exists (if (probe-file pathname) :append :error)
                                     :if-does-not-exist :create)
                 input *standard-input*
                 output *standard-output*
                 *standard-input* (make-echo-stream input file)
                 *standard-output* (make-broadcast-stream output file)))
          (file
           (setq *standard-input* input
                 *standard-output* output)
           (close (shiftf file nil)))
          (t (error "DRIBBLE is not recording.")))
    (values)))

(defun ncl::query (yes no control arguments)
  (loop
    (fresh-line *query-io*)
    (when control
      (apply #'format *query-io* control arguments)
      (write-char #\Space *query-io*))
    (format *query-io* "(~A or ~A) " yes no)
    (finish-output *query-io*)
    (let ((answer (string-trim '(#\Space #\Tab #\Return) (read-line *query-io*))))
      (cond ((string-equal answer yes) (return t))
            ((string-equal answer no) (return nil))))))

(defun common-lisp:y-or-n-p (&optional control &rest arguments)
  (ncl::query "y" "n" control arguments))

(defun common-lisp:yes-or-no-p (&optional control &rest arguments)
  (ncl::query "yes" "no" control arguments))

(symbol-function 'common-lisp:constantly)
