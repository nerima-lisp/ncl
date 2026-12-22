(defun f (q) (flet ((g (x y &optional (a 0) (b 1) (c q)) (list x y a b c))) (g 7 8))) (print (f 3)) (format t "~%SURVIVED~%")
