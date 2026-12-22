(block done (handler-bind ((error #'(lambda (c) (block z (funcall #'(lambda () (return-from z nil)))) (return-from done :ok)))) (let ((*gensym-counter* -1)) (gensym))))
(format t "~%SURVIVED~%")
