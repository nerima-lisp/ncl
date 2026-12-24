//! `LAMBDA`, `STEP`, `TIME`, `TRACE`, `UNTRACE`, `WITH-COMPILATION-UNIT`, and
//! `WITH-CONDITION-RESTARTS`, expanded onto ordinary Lisp forms.

use ncl_object::{
    BuiltinArgs, HeapRootedWord, HeapRootedWords, MultipleValues, ObjectError, Runtime,
    ThreadContext, Word, car, cdr, make_cons, make_string, set_symbol_special, set_symbol_value,
};

use crate::form::{elements, fresh_symbol, symbol};

/// The alist of `(name original . wrapper)` entries `TRACE` maintains.
const TRACED: &str = "NCL-EXT::*TRACED-FUNCTIONS*";

/// A form still to be allocated. `Value` borrows an already rooted object, so
/// building one node never leaves another unrooted.
enum Node<'a> {
    Symbol(&'static str),
    Value(&'a HeapRootedWord),
    Text(&'static str),
    List(Vec<Self>),
}

use Node::{List, Symbol as S, Text, Value as V};

fn build(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    node: &Node<'_>,
) -> Result<HeapRootedWord, ObjectError> {
    let word = match node {
        S(name) => symbol(ctx, runtime, name)?,
        V(value) => value.get(),
        Text(text) => make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?,
        List(items) => {
            let list = HeapRootedWord::new(ctx, Word::NIL)?;
            for item in items.iter().rev() {
                let item = build(ctx, runtime, item)?;
                list.set(make_cons(ctx, runtime, item.get(), list.get())?);
            }
            list.get()
        }
    };
    HeapRootedWord::new(ctx, word)
}

fn expansion(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    node: &Node<'_>,
) -> Result<Word, ObjectError> {
    build(ctx, runtime, node).map(|form| form.get())
}

/// The rooted operands of the macro call in `args`.
fn operands(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
) -> Result<HeapRootedWords, ObjectError> {
    let form = args.required(0)?;
    let parts = elements(ctx, form)?;
    HeapRootedWords::new(ctx, parts.get(1..).ok_or(ObjectError::TypeError)?)
}

fn fresh(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<HeapRootedWord, ObjectError> {
    let symbol = fresh_symbol(ctx, runtime)?;
    HeapRootedWord::new(ctx, symbol)
}

fn quote(node: Node<'_>) -> Node<'_> {
    List(vec![S("QUOTE"), node])
}

fn function(name: &'static str) -> Node<'static> {
    List(vec![S("FUNCTION"), S(name)])
}

/// `(- (clock) start)`.
fn elapsed<'a>(clock: &'static str, start: &'a HeapRootedWord) -> Node<'a> {
    List(vec![S("-"), List(vec![S(clock)]), V(start)])
}

/// `(lambda ...)` as a form is `#'(lambda ...)`.
pub fn expand_lambda(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let form = args.required(0)?;
    if !form.is_cons() {
        return Err(ObjectError::TypeError);
    }
    let form = HeapRootedWord::new(ctx, form)?;
    expansion(ctx, runtime, &List(vec![S("FUNCTION"), V(&form)]))
}

/// NCL has no stepper, so the form is only evaluated.
pub fn expand_step(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let operands = operands(ctx, args)?;
    let [form] = operands.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    expansion(ctx, runtime, &List(vec![S("PROGN"), V(form)]))
}

pub fn expand_time(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let operands = operands(ctx, args)?;
    let [form] = operands.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let real = fresh(ctx, runtime)?;
    let run = fresh(ctx, runtime)?;
    let node = List(vec![
        S("LET"),
        List(vec![
            List(vec![V(&real), List(vec![S("GET-INTERNAL-REAL-TIME")])]),
            List(vec![V(&run), List(vec![S("GET-INTERNAL-RUN-TIME")])]),
        ]),
        List(vec![
            S("MULTIPLE-VALUE-PROG1"),
            V(form),
            List(vec![
                S("FORMAT"),
                S("*TRACE-OUTPUT*"),
                Text("~&Real time: ~D; run time: ~D (internal time units)~%"),
                elapsed("GET-INTERNAL-REAL-TIME", &real),
                elapsed("GET-INTERNAL-RUN-TIME", &run),
            ]),
        ]),
    ]);
    expansion(ctx, runtime, &node)
}

/// NCL compiles each form as it arrives, so the unit only evaluates the option
/// values and then the body.
pub fn expand_with_compilation_unit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let operands = operands(ctx, args)?;
    let Some((options, body)) = operands.split_first() else {
        return Err(ObjectError::TypeError);
    };
    let mut cursor = options.get();
    let mut option_values = HeapRootedWords::new(ctx, &[])?;
    while cursor != Word::NIL {
        let rest = cdr(ctx, cursor)?;
        option_values.push(ctx, car(ctx, rest)?)?;
        cursor = cdr(ctx, rest)?;
    }
    let mut forms = vec![S("PROGN")];
    forms.extend(option_values.iter().map(V));
    let mut inner = vec![S("PROGN")];
    inner.extend(body.iter().map(V));
    forms.push(List(inner));
    expansion(ctx, runtime, &List(forms))
}

pub fn expand_with_condition_restarts(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let operands = operands(ctx, args)?;
    let [condition_form, restarts_form, body @ ..] = operands.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let condition = fresh(ctx, runtime)?;
    let restarts = fresh(ctx, runtime)?;
    let mut protected = vec![S("PROGN")];
    protected.extend(body.iter().map(V));
    let node = List(vec![
        S("LET"),
        List(vec![
            List(vec![V(&condition), V(condition_form)]),
            List(vec![V(&restarts), V(restarts_form)]),
        ]),
        List(vec![
            S("NCL-EXT::ASSOCIATE-RESTARTS"),
            V(&condition),
            V(&restarts),
        ]),
        List(vec![
            S("UNWIND-PROTECT"),
            List(protected),
            List(vec![S("NCL-EXT::DISSOCIATE-RESTARTS"), V(&restarts)]),
        ]),
    ]);
    expansion(ctx, runtime, &node)
}

/// `(remove 'name traced :key #'car :test #'equal)`, stored back.
fn forget(name: &HeapRootedWord) -> Node<'_> {
    List(vec![
        S("SETQ"),
        S(TRACED),
        List(vec![
            S("REMOVE"),
            quote(V(name)),
            S(TRACED),
            S("KEYWORD::KEY"),
            function("CAR"),
            S("KEYWORD::TEST"),
            function("EQUAL"),
        ]),
    ])
}

fn entry_of(name: &HeapRootedWord) -> Node<'_> {
    List(vec![
        S("ASSOC"),
        quote(V(name)),
        S(TRACED),
        S("KEYWORD::TEST"),
        function("EQUAL"),
    ])
}

/// Whether `entry`'s wrapper is still the definition of the name `name` yields.
fn installed<'a>(entry: &'a HeapRootedWord, name: impl Fn() -> Node<'a>) -> Node<'a> {
    List(vec![
        S("AND"),
        V(entry),
        List(vec![S("FBOUNDP"), name()]),
        List(vec![
            S("EQ"),
            List(vec![S("FDEFINITION"), name()]),
            List(vec![S("CDR"), List(vec![S("CDR"), V(entry)])]),
        ]),
    ])
}

fn restore<'a>(entry: &'a HeapRootedWord, name: impl Fn() -> Node<'a>) -> Node<'a> {
    List(vec![
        S("WHEN"),
        installed(entry, &name),
        List(vec![
            S("SETF"),
            List(vec![S("FDEFINITION"), name()]),
            List(vec![S("CAR"), List(vec![S("CDR"), V(entry)])]),
        ]),
    ])
}

struct Temporaries {
    entry: HeapRootedWord,
    original: HeapRootedWord,
    wrapper: HeapRootedWord,
    arguments: HeapRootedWord,
    results: HeapRootedWord,
}

/// `(format *trace-output* control 'name value)`.
fn report<'a>(
    control: &'static str,
    name: &'a HeapRootedWord,
    value: &'a HeapRootedWord,
) -> Node<'a> {
    List(vec![
        S("FORMAT"),
        S("*TRACE-OUTPUT*"),
        Text(control),
        quote(V(name)),
        V(value),
    ])
}

/// The function that reports each call of `name` around the original one.
fn wrapper_lambda<'a>(name: &'a HeapRootedWord, temporaries: &'a Temporaries) -> Node<'a> {
    let Temporaries {
        original,
        arguments,
        results,
        ..
    } = temporaries;
    List(vec![
        S("LAMBDA"),
        List(vec![S("&REST"), V(arguments)]),
        report("~&Call ~S with arguments ~S~%", name, arguments),
        List(vec![
            S("LET"),
            List(vec![List(vec![
                V(results),
                List(vec![
                    S("MULTIPLE-VALUE-LIST"),
                    List(vec![S("APPLY"), V(original), V(arguments)]),
                ]),
            ])]),
            report("~&~S returned ~S~%", name, results),
            List(vec![S("VALUES-LIST"), V(results)]),
        ]),
    ])
}

fn trace_one<'a>(name: &'a HeapRootedWord, temporaries: &'a Temporaries) -> Node<'a> {
    let Temporaries {
        entry,
        original,
        wrapper,
        ..
    } = temporaries;
    let install = List(vec![
        S("LET*"),
        List(vec![
            List(vec![
                V(original),
                List(vec![S("FDEFINITION"), quote(V(name))]),
            ]),
            List(vec![
                V(wrapper),
                List(vec![S("FUNCTION"), wrapper_lambda(name, temporaries)]),
            ]),
        ]),
        forget(name),
        List(vec![
            S("SETQ"),
            S(TRACED),
            List(vec![
                S("CONS"),
                List(vec![
                    S("CONS"),
                    quote(V(name)),
                    List(vec![S("CONS"), V(original), V(wrapper)]),
                ]),
                S(TRACED),
            ]),
        ]),
        List(vec![
            S("SETF"),
            List(vec![S("FDEFINITION"), quote(V(name))]),
            V(wrapper),
        ]),
    ]);
    List(vec![
        S("LET"),
        List(vec![List(vec![V(entry), entry_of(name)])]),
        List(vec![
            S("UNLESS"),
            installed(entry, || quote(V(name))),
            install,
        ]),
    ])
}

pub fn expand_trace(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let names = operands(ctx, args)?;
    if names.is_empty() {
        let node = List(vec![S("MAPCAR"), function("CAR"), S(TRACED)]);
        return expansion(ctx, runtime, &node);
    }
    let temporaries = Temporaries {
        entry: fresh(ctx, runtime)?,
        original: fresh(ctx, runtime)?,
        wrapper: fresh(ctx, runtime)?,
        arguments: fresh(ctx, runtime)?,
        results: fresh(ctx, runtime)?,
    };
    let mut forms = vec![S("PROGN")];
    forms.extend(names.iter().map(|name| trace_one(name, &temporaries)));
    forms.push(quote(List(names.iter().map(V).collect())));
    expansion(ctx, runtime, &List(forms))
}

pub fn expand_untrace(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let names = operands(ctx, args)?;
    let entry = fresh(ctx, runtime)?;
    let mut forms = vec![S("PROGN")];
    if names.is_empty() {
        forms.push(List(vec![
            S("DOLIST"),
            List(vec![V(&entry), S(TRACED)]),
            restore(&entry, || List(vec![S("CAR"), V(&entry)])),
        ]));
        forms.push(List(vec![S("SETQ"), S(TRACED), S("NIL")]));
    } else {
        forms.extend(names.iter().map(|name| {
            List(vec![
                S("LET"),
                List(vec![List(vec![V(&entry), entry_of(name)])]),
                restore(&entry, || quote(V(name))),
                forget(name),
            ])
        }));
    }
    forms.push(S("NIL"));
    expansion(ctx, runtime, &List(forms))
}

/// Declare the variable `TRACE` keeps its entries in.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let variable = symbol(ctx, runtime, TRACED)?;
    set_symbol_special(ctx, variable, true)?;
    set_symbol_value(ctx, variable, Word::NIL)
}
