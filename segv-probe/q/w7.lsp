(defun g (x y &optional a b c) (list x y a b c)) (print (g 7 8 9 10 11)) (print (apply (function g) (list 1 2))) (print (apply (function g) (list 1 2 3 4 5)))
