(defun f (p) (block nil (tagbody (if p (go end)) (print 1) end) nil) p) (print (f nil)) (print (f 4)) (format t "~%SURVIVED~%")
