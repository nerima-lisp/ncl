(defun f () (let ((a 1)) (tagbody (setq a 2) (funcall #'(lambda () (go e))) (setq a 3) e) a)) (print (f)) (format t "~%SURVIVED~%")
