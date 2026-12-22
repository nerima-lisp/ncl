(defun f () (let ((a nil) (l '(1 2))) (tagbody top (funcall #'(lambda () (setf a l))) (setq l (cdr l)) (if l (go top))) a)) (print (f)) (format t "~%SURVIVED~%")
