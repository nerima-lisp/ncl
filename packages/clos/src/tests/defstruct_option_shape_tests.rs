use super::*;

#[derive(Clone, Copy)]
pub(super) enum Datum<'a> {
    Symbol(&'a str),
    /// A symbol of the `COMMON-LISP` package.
    Standard(&'a str),
    Keyword(&'a str),
    Text(&'a str),
    Uninterned(&'a str),
    Word(Word),
    List(&'a [Self]),
    /// A list whose last element is the final CDR.
    Dotted(&'a [Self]),
}

use Datum::{Keyword as K, Text};
pub(super) use Datum::{List as L, Symbol as S};

pub(super) fn build<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    datum: Datum<'_>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    match datum {
        Datum::Symbol(name) => scope.intern(runtime, "NCL", name),
        Datum::Standard(name) => scope.intern(runtime, COMMON_LISP, name),
        Datum::Keyword(name) => scope.intern(runtime, "KEYWORD", name),
        Datum::Text(text) => scope.make_string(runtime, &text.chars().collect::<Vec<_>>()),
        Datum::Uninterned(name) => {
            let name = scope.make_string(runtime, &name.chars().collect::<Vec<_>>())?;
            let name = scope.get(name).as_word();
            let symbol = ncl_object::make_symbol(scope.context_mut(), runtime, name)?;
            Ok(scope.root(Local::from_word(symbol)))
        }
        Datum::Word(word) => Ok(scope.root(Local::from_word(word))),
        Datum::Dotted(items) => {
            let Some((last, heads)) = items.split_last() else {
                return Err(ObjectError::Layout);
            };
            let mut tail = build(scope, runtime, *last)?;
            for item in heads.iter().rev() {
                let head = build(scope, runtime, *item)?;
                let head = scope.get(head).as_word();
                let rest = scope.get(tail).as_word();
                let cell = ncl_object::make_cons(scope.context_mut(), runtime, head, rest)?;
                tail = scope.root(Local::from_word(cell));
            }
            Ok(tail)
        }
        Datum::List(items) => {
            let mut values = scope.root_many(&[]);
            for item in items {
                let handle = build(scope, runtime, *item)?;
                push_helper_handle(scope, &mut values, handle);
            }
            scope.make_list(runtime, &values)
        }
    }
}

/// Expand each `(defstruct . form)` of `before`, then `tail`, and return the
/// names the last one `DEFUN`s.
pub(super) fn defined_after(
    before: &[&[Datum<'_>]],
    tail: &[Datum<'_>],
) -> Result<Vec<String>, ObjectError> {
    let mut names = expansions("DEFUN", before, tail)?
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    names.sort();
    Ok(names)
}

/// The name and the rendered second operand of each `operator` form in the
/// last expansion.
pub(super) fn expansions(
    operator: &str,
    before: &[&[Datum<'_>]],
    tail: &[Datum<'_>],
) -> Result<Vec<(String, String)>, ObjectError> {
    expansions_after_rejected(operator, before, &[], tail)
}

/// Like `expansions`, after also attempting each definition of `rejected`,
/// which must fail.
pub(super) fn expansions_after_rejected(
    operator: &str,
    before: &[&[Datum<'_>]],
    rejected: &[&[Datum<'_>]],
    tail: &[Datum<'_>],
) -> Result<Vec<(String, String)>, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    let mut scope = Scope::new(&mut ctx);
    let defstruct = scope.intern(&runtime, COMMON_LISP, "DEFSTRUCT")?;
    let defstruct = scope.get(defstruct).as_word();
    let mut expansion = Word::NIL;
    let accepted = before.iter().map(|definition| (*definition, true));
    let refused = rejected.iter().map(|definition| (*definition, false));
    for (definition, accept) in accepted.chain(refused).chain([(tail, true)]) {
        let mut items = vec![Datum::Word(defstruct)];
        items.extend_from_slice(definition);
        let form = build(&mut scope, &runtime, L(&items))?;
        let input = [scope.get(form).as_word()];
        let result = defstruct_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&input),
            &mut MultipleValues::new(),
        );
        if accept {
            expansion = result?;
        } else if result.is_ok() {
            return Err(ObjectError::Layout);
        }
    }
    let operator = scope.intern(&runtime, COMMON_LISP, operator)?;
    let operator = scope.get(operator).as_word();
    let mut found = Vec::new();
    for form in form_elements(scope.context(), expansion)?
        .into_iter()
        .skip(1)
    {
        if !form.is_cons() {
            continue;
        }
        let fields = form_elements(scope.context(), form)?;
        if fields.first() == Some(&operator) {
            let name = *fields.get(1).ok_or(ObjectError::Layout)?;
            let operand = *fields.get(2).ok_or(ObjectError::Layout)?;
            found.push((
                symbol_name_string(scope.context(), name)?,
                render(scope.context(), operand)?,
            ));
        }
    }
    Ok(found)
}

fn render(ctx: &ThreadContext, value: Word) -> Result<String, ObjectError> {
    if value == Word::NIL {
        return Ok("NIL".to_owned());
    }
    if value == Word::TRUE {
        return Ok("T".to_owned());
    }
    if let Ok(number) = ncl_object::Fixnum::try_from_word(value) {
        return Ok(number.value().to_string());
    }
    if !value.is_cons() {
        return symbol_name_string(ctx, value);
    }
    let items = form_elements(ctx, value)?
        .into_iter()
        .map(|item| render(ctx, item))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("({})", items.join(" ")))
}

fn defined_functions(tail: &[Datum<'_>]) -> Result<Vec<String>, ObjectError> {
    let parent = [S("BASE"), S("A"), S("B")];
    defined_after(&[&parent], tail)
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names = names.iter().map(ToString::to_string).collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn options_without_arguments_keep_their_defaults() -> Result<(), ObjectError> {
    let expected = sorted(&["MAKE-S", "S-P", "COPY-S", "S-X"]);
    for option in [
        K("CONSTRUCTOR"),
        L(&[K("CONSTRUCTOR")]),
        K("PREDICATE"),
        L(&[K("PREDICATE")]),
        K("COPIER"),
        L(&[K("COPIER")]),
        L(&[K("PRINT-FUNCTION")]),
    ] {
        let header = [S("S"), option];
        assert_eq!(defined_functions(&[L(&header), S("X")])?, expected);
    }
    Ok(())
}

#[test]
fn conc_name_accepts_every_designator() -> Result<(), ObjectError> {
    let character = Datum::Word(Word::character(u32::from('Q')));
    for (option, accessor) in [
        (K("CONC-NAME"), "X"),
        (L(&[K("CONC-NAME")]), "X"),
        (L(&[K("CONC-NAME"), Datum::Word(Word::NIL)]), "X"),
        (L(&[K("CONC-NAME"), character]), "QX"),
        (L(&[K("CONC-NAME"), Text("W-")]), "W-X"),
    ] {
        let header = [S("S"), option];
        let names = defined_functions(&[L(&header), S("X")])?;
        assert_eq!(names, sorted(&["MAKE-S", "S-P", "COPY-S", accessor]));
    }
    Ok(())
}

#[test]
fn documentation_string_is_not_a_slot() -> Result<(), ObjectError> {
    assert_eq!(
        defined_functions(&[S("S"), Text("documentation"), S("X")])?,
        sorted(&["MAKE-S", "S-P", "COPY-S", "S-X"])
    );
    Ok(())
}

#[test]
fn include_accepts_list_form_and_bare_slot_overrides() -> Result<(), ObjectError> {
    let expected = sorted(&["MAKE-S", "S-P", "COPY-S", "S-A", "S-B"]);
    let listed = [S("BASE"), L(&[S("A"), Datum::Word(Word::fixnum(1))])];
    for include in [
        L(&[K("INCLUDE"), L(&listed)]),
        L(&[K("INCLUDE"), S("BASE"), S("B")]),
    ] {
        let header = [S("S"), include];
        assert_eq!(defined_functions(&[L(&header)])?, expected);
    }
    let header = [S("S"), L(&[K("INCLUDE"), Datum::Word(Word::NIL)])];
    assert_eq!(
        defined_functions(&[L(&header)])?,
        sorted(&["MAKE-S", "S-P", "COPY-S"])
    );
    Ok(())
}

#[test]
fn malformed_options_are_rejected() {
    for option in [
        K("INCLUDE"),
        L(&[]),
        L(&[K("TYPE"), S("HASH-TABLE")]),
        L(&[K("TYPE"), L(&[S("ARRAY"), S("T")])]),
        L(&[K("TYPE"), L(&[S("VECTOR")])]),
        L(&[K("TYPE"), L(&[Datum::Word(Word::fixnum(1)), S("T")])]),
        L(&[K("TYPE"), Datum::Word(Word::fixnum(1))]),
        L(&[K("CONC-NAME"), Datum::Word(Word::fixnum(1))]),
        L(&[K("CONSTRUCTOR"), Datum::Word(Word::fixnum(1))]),
        L(&[K("PREDICATE"), Datum::Word(Word::fixnum(1))]),
        L(&[K("COPIER"), Datum::Word(Word::fixnum(1))]),
        L(&[Datum::Word(Word::fixnum(1))]),
        L(&[K("TYPE"), Datum::Word(Word::fixnum(1))]),
        L(&[K("TYPE"), L(&[Datum::Word(Word::fixnum(1)), S("T")])]),
        L(&[
            K("INCLUDE"),
            S("BASE"),
            L(&[
                S("A"),
                Datum::Word(Word::fixnum(1)),
                Datum::Word(Word::fixnum(1)),
                Datum::Word(Word::fixnum(1)),
            ]),
        ]),
    ] {
        let header = [S("S"), option];
        assert!(defined_functions(&[L(&header)]).is_err());
    }
}

#[test]
fn dotted_option_lists_are_rejected() {
    for option in [
        L(&[K("TYPE"), Datum::Dotted(&[S("VECTOR"), S("T")])]),
        L(&[K("INCLUDE"), Datum::Dotted(&[S("BASE"), S("A")])]),
        L(&[K("INCLUDE"), S("BASE"), Datum::Dotted(&[S("A"), S("B")])]),
    ] {
        let header = [S("S"), option];
        assert!(defined_functions(&[L(&header)]).is_err());
    }
}
