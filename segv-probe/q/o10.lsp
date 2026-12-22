(defun f (q) (flet ((g (&optional (a 0) (b 1) (c 2) (d 3) (e q)) (list a b c d e))) (g))) (print (f 3)) (format t "~%SURVIVED~%")
