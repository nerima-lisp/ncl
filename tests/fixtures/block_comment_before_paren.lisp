;;; A `#| ... |#` comment followed by whitespace and then `)` must not end the
;;; list early; the ANSI package tests write `(car #| :inherited |# )`.
(list
 (multiple-value-list (find-symbol "CAR" "COMMON-LISP" #| :inherited |# ))
 (multiple-value-list (find-symbol "CAR"
                                   #| nested #| comment |# |#
                                   ))
 (read-from-string "(car #| :inherited |# )"))
