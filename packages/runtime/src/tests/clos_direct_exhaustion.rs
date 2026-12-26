//! CLOS builtins and expanders report an exhausted heap and succeed once space
//! is returned. They are called without compiling a form, so every allocation
//! that fails is one of their own.

use crate::tests_clos_exhaustion::{FILLERS, STEPS, fill};
use crate::{Runtime, RuntimeError};
use ncl_object::{
    BuiltinFunctionCaller, HeapRootedWord, Local, MultipleValues, ObjectError, Scope,
    StorageCondition, Word,
};

/// The call used by `attempt`, repeating the last only when allowed.
fn nth_call(
    runtime: &Runtime,
    calls: Word,
    attempt: usize,
    repeat: bool,
) -> Result<Word, ObjectError> {
    let mut cell = calls;
    for _ in 0..attempt {
        let next = ncl_object::cdr(&runtime.context, cell)?;
        if next == Word::NIL {
            assert!(repeat, "ran out of fresh calls after {attempt} failures");
            break;
        }
        cell = next;
    }
    ncl_object::car(&runtime.context, cell)
}

/// Apply the function named by the head of `call` to the rest of it.
fn apply(runtime: &mut Runtime, call: Word) -> Result<(Word, usize), ObjectError> {
    let thread = runtime.context.thread_access().as_non_null();
    let mut invocation = crate::support::NativeInvocation {
        object: &runtime.object,
        context: &mut runtime.context,
    };
    let previous = ncl_sys::replace_native_context(
        thread,
        Some(std::ptr::NonNull::from(&mut invocation).cast()),
    );
    let result = apply_with_context(invocation.context, invocation.object, call);
    let _ = ncl_sys::replace_native_context(thread, previous);
    result
}

fn apply_with_context(
    context: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    call: Word,
) -> Result<(Word, usize), ObjectError> {
    let mut scope = Scope::new(context);
    let words = scope.list_to_handle_vec(Local::from_word(call))?;
    let name = *words.as_slice().first().ok_or(ObjectError::Layout)?;
    let name = scope.get(name).as_word();
    let function = ncl_object::symbol_function(scope.context(), name)?;
    let function = scope.root(Local::from_word(function));
    let mut arguments = scope.root_many(&[]);
    for handle in words.iter().copied().skip(1) {
        let word = scope.get(handle).as_word();
        arguments.push(&mut scope, Local::from_word(word));
    }
    let mut values = MultipleValues::new();
    let result = scope.call_function(
        runtime,
        function,
        &arguments,
        &mut BuiltinFunctionCaller,
        &mut values,
    )?;
    let count = if values.is_explicit() {
        values.as_slice().len()
    } else {
        1
    };
    Ok((scope.get(result).as_word(), count))
}

#[test]
fn diagnose_ensure_generic_evaluator_context() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let call = runtime.eval("(list 'ensure-generic-function 'fresh :lambda-list '(a b))")?;
    let call = HeapRootedWord::new(&runtime.context, call)?;
    assert!(runtime.context.evaluator_runtime().is_none());
    assert_eq!(apply(&mut runtime, call.get()), Err(ObjectError::Layout));
    let bound = runtime.eval("(fboundp 'fresh)")?;
    assert_eq!(bound, Word::NIL);
    runtime.with_evaluator_access(|runtime| {
        assert!(apply(runtime, call.get()).is_ok());
        Ok(())
    })?;
    let bound = runtime.eval("(if (fboundp 'fresh) t nil)")?;
    assert_eq!(bound, Word::TRUE);
    Ok(())
}

#[test]
fn diagnose_ensure_generic_exhaustion_with_evaluator() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let call = runtime.eval("(list 'ensure-generic-function 'fresh :lambda-list '(a b))")?;
    let call = HeapRootedWord::new(&runtime.context, call)?;
    let mut steps = Vec::new();
    fill(&mut runtime, 8, STEPS, &mut steps);
    let mut rest = Vec::new();
    for size in FILLERS {
        fill(&mut runtime, size, usize::MAX, &mut rest);
    }
    fill(&mut runtime, 1, usize::MAX, &mut rest);
    let mut failures = 0;
    loop {
        let result = runtime.with_evaluator_access(|runtime| Ok(apply(runtime, call.get())))?;
        match result {
            Ok(_) => break,
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => failures += 1,
            Err(error) => panic!("call {failures}: {error:?}"),
        }
        let returned = steps.pop().or_else(|| rest.pop());
        assert!(returned.is_some(), "ensure-generic-function never recovered");
        drop(returned);
        runtime.context.collect(true)?;
    }
    assert!(failures > 0);
    drop(steps);
    drop(rest);
    runtime.context.collect(true)?;
    let bound = runtime.eval("(if (fboundp 'fresh) t nil)")?;
    assert_eq!(bound, Word::TRUE);
    Ok(())
}

/// Exhaust the heap, then return one block at a time until a call from `calls`
/// succeeds. Every earlier call must report the exhausted heap, and `check`
/// must answer `expected` about the value bound to `*answer*`.
pub fn recovers(
    setup: &[&str],
    calls: &str,
    check: &str,
    expected: &str,
) -> Result<(), RuntimeError> {
    exercise(setup, calls, check, expected, Mode::Recover)
}

pub fn recovers_fresh(
    setup: &[&str],
    calls: &str,
    check: &str,
    expected: &str,
) -> Result<(), RuntimeError> {
    exercise(setup, calls, check, expected, Mode::Fresh)
}

pub fn succeeds_when_full(
    setup: &[&str],
    calls: &str,
    check: &str,
    expected: &str,
) -> Result<(), RuntimeError> {
    exercise(setup, calls, check, expected, Mode::Full)
}

pub fn recovers_dispatch(
    setup: &[&str],
    calls: &str,
    check: &str,
    expected: &str,
) -> Result<(), RuntimeError> {
    exercise(setup, calls, check, expected, Mode::Dispatch)
}

#[derive(Clone, Copy)]
enum Mode {
    Recover,
    Fresh,
    Full,
    Dispatch,
}

fn exercise(
    setup: &[&str],
    calls: &str,
    check: &str,
    expected: &str,
    mode: Mode,
) -> Result<(), RuntimeError> {
    let repeat = !matches!(mode, Mode::Fresh);
    let expect_failure = !matches!(mode, Mode::Full);
    let check_dispatch = matches!(mode, Mode::Dispatch);
    let mut runtime = Runtime::new()?;
    for source in setup {
        runtime.eval(source)?;
    }
    runtime.eval(
        "(defvar *answer*) (defvar *value-count*) (defvar *attempt*) (defvar *entered* nil)",
    )?;
    let answer = runtime.eval("'*answer*")?;
    let answer = HeapRootedWord::new(&runtime.context, answer)?;
    let count_symbol = runtime.eval("'*value-count*")?;
    let count_symbol = HeapRootedWord::new(&runtime.context, count_symbol)?;
    let attempt_symbol = runtime.eval("'*attempt*")?;
    let attempt_symbol = HeapRootedWord::new(&runtime.context, attempt_symbol)?;
    let entered_symbol = runtime.eval("'*entered*")?;
    let entered_symbol = HeapRootedWord::new(&runtime.context, entered_symbol)?;
    let calls = runtime.eval(calls)?;
    let calls = HeapRootedWord::new(&runtime.context, calls)?;
    let mut steps = Vec::new();
    fill(&mut runtime, 8, STEPS, &mut steps);
    let mut rest = Vec::new();
    for size in FILLERS {
        fill(&mut runtime, size, usize::MAX, &mut rest);
    }
    // A gap too small for those still holds a cons.
    fill(&mut runtime, 1, usize::MAX, &mut rest);
    let mut failures = 0_usize;
    loop {
        let call = nth_call(&runtime, calls.get(), failures, repeat)?;
        ncl_object::set_symbol_value(&mut runtime.context, attempt_symbol.get(), call)?;
        match apply(&mut runtime, call) {
            Ok((value, count)) => {
                ncl_object::set_symbol_value(&mut runtime.context, answer.get(), value)?;
                let count = i64::try_from(count).map_err(|_| ObjectError::Layout)?;
                ncl_object::set_symbol_value(
                    &mut runtime.context,
                    count_symbol.get(),
                    Word::fixnum(count),
                )?;
                break;
            }
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) if expect_failure => {
                if check_dispatch && failures == 0 {
                    assert_eq!(
                        ncl_object::symbol_value(&runtime.context, entered_symbol.get())?,
                        Word::NIL
                    );
                }
                failures += 1;
            }
            Err(error) => panic!("call {failures} of {check}: {error:?}"),
        }
        let returned = steps.pop().or_else(|| rest.pop());
        assert!(returned.is_some(), "{check} never recovered");
        drop(returned);
        runtime.context.collect(true)?;
    }
    drop(steps);
    drop(rest);
    runtime.context.collect(true)?;
    let actual = runtime.eval(check)?;
    assert_eq!(runtime.format_result(actual), expected, "{check}");
    assert!(
        !expect_failure || failures > 0,
        "{check} never saw an exhausted heap"
    );
    Ok(())
}

pub fn succeeds_sequence_when_full(setup: &[&str], calls: &str) -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    for source in setup {
        runtime.eval(source)?;
    }
    let calls = runtime.eval(calls)?;
    let calls = HeapRootedWord::new(&runtime.context, calls)?;
    let mut steps = Vec::new();
    fill(&mut runtime, 8, STEPS, &mut steps);
    let mut rest = Vec::new();
    for size in FILLERS {
        fill(&mut runtime, size, usize::MAX, &mut rest);
    }
    fill(&mut runtime, 1, usize::MAX, &mut rest);
    let mut list = calls.get();
    while list != Word::NIL {
        let pair = ncl_object::car(&runtime.context, list)?;
        let call = ncl_object::car(&runtime.context, pair)?;
        let tail = ncl_object::cdr(&runtime.context, pair)?;
        let expected = ncl_object::car(&runtime.context, tail)?;
        let expected = HeapRootedWord::new(&runtime.context, expected)?;
        let current = HeapRootedWord::new(&runtime.context, list)?;
        let (actual, _) = apply(&mut runtime, call)?;
        assert_eq!(actual, expected.get());
        list = ncl_object::cdr(&runtime.context, current.get())?;
    }
    Ok(())
}

#[test]
fn make_instance_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    recovers(
        &[
            "(defclass point () ((x :initarg :x) (y :initarg :y :initform 2)) \
           (:default-initargs :x 7))",
        ],
        "(list (list 'make-instance (find-class 'point) :y 3))",
        "(list (slot-value *answer* 'x) (slot-value *answer* 'y))",
        "(7 3)",
    )
}

#[test]
fn allocate_instance_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    recovers(
        &["(defclass point () ((x :initarg :x)))"],
        "(list (list 'allocate-instance (find-class 'point)))",
        "(slot-boundp *answer* 'x)",
        "NIL",
    )
}

/// An interrupted `CHANGE-CLASS` leaves its instance partly changed, so every
/// attempt gets a fresh one.
const FRESH_INSTANCES: &str = "(let ((calls '())) \
    (dotimes (i 600) \
      (setq calls (cons (list 'change-class (make-instance 'old :x 4) TARGET :z 8) calls))) \
    calls)";

fn change_class_recovers(target: &str) -> Result<(), RuntimeError> {
    recovers_fresh(
        &[
            "(defclass old () ((x :initarg :x)))",
            "(defclass new () ((x :initarg :x) (z :initarg :z :initform 3) \
             (n :allocation :class :initform 9)))",
            "(make-instance 'new)",
        ],
        &FRESH_INSTANCES.replace("TARGET", target),
        "(list (slot-value *answer* 'x) (slot-value *answer* 'z) (slot-value *answer* 'n))",
        "(4 8 9)",
    )
}

#[test]
fn change_class_to_a_class_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    change_class_recovers("(find-class 'new)")
}

#[test]
fn change_class_to_a_name_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    change_class_recovers("'new")
}

const TWO_METHODS: [&str; 3] = [
    "(defgeneric g (x))",
    "(defmethod g ((x integer)) (1+ x))",
    "(defmethod g (x) 0)",
];

#[test]
fn compute_applicable_methods_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    recovers(
        &TWO_METHODS,
        "(list (list 'compute-applicable-methods #'g (list 5)))",
        "(length *answer*)",
        "2",
    )
}

#[test]
fn remove_method_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    recovers(
        &TWO_METHODS,
        "(list (list 'remove-method #'g (find-method #'g nil (list (find-class 'integer)))))",
        "(g 1)",
        "0",
    )
}

#[test]
fn add_method_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    recovers(
        &[
            "(defgeneric g (x))",
            "(defmethod g ((x integer)) (1+ x))",
            "(defvar *method* (find-method #'g nil (list (find-class 'integer))))",
            "(remove-method #'g *method*)",
        ],
        "(list (list 'add-method #'g *method*))",
        "(g 1)",
        "2",
    )
}

fn load_form_recovers(definition: &str, arguments: &str, check: &str) -> Result<(), RuntimeError> {
    recovers(
        &[definition],
        &format!("(list (list 'make-load-form-saving-slots {arguments}))"),
        check,
        "T",
    )
}

#[test]
fn load_form_of_an_instance_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    load_form_recovers(
        "(defclass point () ((x :initarg :x)))",
        "(make-instance 'point :x 1)",
        "(eq (class-of (eval *answer*)) (find-class 'point))",
    )
}

#[test]
fn load_form_of_selected_slots_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    load_form_recovers(
        "(defclass point () ((x :initarg :x) (y :initarg :y)))",
        "(make-instance 'point :x 1 :y 2) :slot-names '(y)",
        "(eq (class-of (eval *answer*)) (find-class 'point))",
    )
}

#[test]
fn load_form_of_a_structure_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    load_form_recovers(
        "(defstruct record a b)",
        "(make-record :a 7 :b 8)",
        "(record-p (eval *answer*))",
    )
}

/// Expanding `form` under exhaustion, then evaluating the expansion, must
/// behave as `check` expects.
fn expansion_recovers(
    setup: &[&str],
    operator: &str,
    form: &str,
    check: &str,
    expected: &str,
) -> Result<(), RuntimeError> {
    recovers(
        setup,
        &format!("(list (list '{operator} '{form} nil))"),
        check,
        expected,
    )
}

#[test]
fn defclass_expansion_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    expansion_recovers(
        &[],
        "defclass",
        "(defclass w () ((a :initarg :a :initform 1 :accessor wa :reader wr :writer ww \
         :type integer :documentation \"d\") (s :allocation :class :initform 5) b) \
         (:default-initargs :a 2) (:documentation \"c\"))",
        "(progn (eval *answer*) (wa (make-instance 'w)))",
        "2",
    )
}

#[test]
fn defmethod_expansion_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    expansion_recovers(
        &["(defgeneric e (x &key z))"],
        "defmethod",
        "(defmethod e ((x integer) &key (z 2) &aux (w z)) (declare (ignorable w)) \
         (list x w (next-method-p)))",
        "(progn (eval *answer*) (e 1))",
        "(1 2 NIL)",
    )
}

#[test]
fn setf_defmethod_expansion_reports_exhaustion_and_recovers() -> Result<(), RuntimeError> {
    expansion_recovers(
        &["(defvar *cell* (list 1))"],
        "defmethod",
        "(defmethod (setf head) (value (place cons)) (setf (car place) value))",
        "(progn (eval *answer*) (eval '(setf (head *cell*) 9)) *cell*)",
        "(9)",
    )
}
