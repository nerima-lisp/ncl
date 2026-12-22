(defun f (d) (block b4 (flet ((g (x &optional (y (prog1 0 (return-from b4 0) 0)) (z d)) (list x y z))) (g 1)))) (print (f 7)) (format t "~%SURVIVED~%")
