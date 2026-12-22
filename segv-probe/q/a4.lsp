(defun f () (let ((a nil)) (block b (if (car (list t)) (handler-bind ((error #'(lambda (c) (setf a t) (return-from b nil)))) (error "x")) 3)) a)) (print (f))
(format t "~%SURVIVED~%")
