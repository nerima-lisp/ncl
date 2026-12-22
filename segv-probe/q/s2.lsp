(defun f () (let ((a nil) (l '(1 2))) (block nil (tagbody top (if (endp l) (return nil)) (funcall #'(lambda () (setf a l))) (setq l (cdr l)) (go top))) a)) (print (f)) (format t "~%SURVIVED~%")
