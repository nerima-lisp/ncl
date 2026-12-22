(print (let ((a nil)) (block b (if (car (list t)) (funcall #'(lambda () (setf a t) (return-from b nil))) 3)) a))
(format t "~%SURVIVED~%")
