(defun h (a b c d e) (list a b c d e)) (print (handler-case (h 1) (program-error () :pe)))
