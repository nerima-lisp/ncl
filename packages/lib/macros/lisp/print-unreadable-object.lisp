(defmacro common-lisp:print-unreadable-object ((object stream &key type identity) &body body)
  (let ((o (gensym)) (s (gensym)) (type-p (gensym)) (identity-p (gensym)))
    (append
     (list 'let (list (list o object) (list s stream) (list type-p type) (list identity-p identity))
           (list 'when '*print-readably*
                 (list 'error ''print-not-readable :object o))
           (list 'write-string "#<" s)
           (list 'when type-p
                 (list 'write-string (list 'string (list 'class-name (list 'class-of o))) s)
                 (list 'write-char #\Space s)))
     body
     (list (list 'when identity-p
                 ;; Without body forms the type has already written the separator.
                 (list 'unless (if body nil type-p) (list 'write-char #\Space s))
                 (list 'write-string (list 'ncl-ext::object-identity o) s))
           (list 'write-char #\> s)
           nil))))
