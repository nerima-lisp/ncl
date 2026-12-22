(defun f () (let ((a nil) (l '(1 2))) (block nil (tagbody top (if (endp l) (go end)) (funcall #'(lambda () (setf a l))) (setq l (cdr l)) (go top) end) nil) a)) (print (f)) (format t "~%SURVIVED~%")
