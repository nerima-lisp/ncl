(defun f () (let ((a nil)) (tagbody (go end) end) (block nil (tagbody (funcall #'(lambda () (setf a 1))) end) nil) a)) (print (f)) (format t "~%SURVIVED~%")
