(defun f (c) (flet ((g (x y &optional (z (- 3 (catch 'ct2 (throw 'ct2 c))))) z)) (g 1 2))) (print (f 7)) (format t "~%SURVIVED~%")
