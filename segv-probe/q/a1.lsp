(defun f () (let* ((aborted nil) r) (block aborted (setf r (if (car (list t)) (handler-bind ((error #'(lambda (c) (setf aborted t) (setf r (list c)) (return-from aborted nil)))) (error "x")) 3))) aborted)) (print (f))
(format t "~%SURVIVED~%")
