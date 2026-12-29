//! A malformed metaobject and a failed allocation are errors, wherever a class,
//! a method or a method combination is looked up or defined.

use super::*;
use Datum::{Keyword as K, List as L, Standard as C, Symbol as S};
use ncl_object::{Handle, HandleVec, StorageCondition};
use ncl_packages::RuntimePackageOperations;

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; an attempt allocates far fewer times than this.
const ALLOCATION_LIMIT: usize = 4096;
/// Neither a list, a symbol nor a class.
const NUMBER: Word = Word::fixnum(5);

pub type Operator = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;
pub type Prepare = for<'ctx> fn(&mut Scope<'ctx>, &Runtime) -> Result<HandleVec<'ctx>, ObjectError>;

#[derive(Clone, Copy)]
enum Datum<'a> {
    Symbol(&'a str),
    Standard(&'a str),
    Keyword(&'a str),
    Word(Word),
    List(&'a [Self]),
}

fn build<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    datum: Datum<'_>,
) -> Result<Handle<'ctx>, ObjectError> {
    match datum {
        Datum::Symbol(name) => scope.intern(runtime, "NCL", name),
        Datum::Standard(name) => scope.intern(runtime, COMMON_LISP, name),
        Datum::Keyword(name) => scope.intern(runtime, "KEYWORD", name),
        Datum::Word(word) => Ok(scope.root(Local::from_word(word))),
        Datum::List(items) => {
            let mut values = scope.root_many(&[]);
            for item in items {
                let value = build(scope, runtime, *item)?;
                push_helper_handle(scope, &mut values, value);
            }
            scope.make_list(runtime, &values)
        }
    }
}

pub fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    Ok((runtime, ctx))
}

pub fn run(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    operator: Operator,
    words: &[Word],
) -> Result<Word, ObjectError> {
    operator(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(words),
        &mut MultipleValues::new(),
    )
}

/// Fails each allocation of calling `operator` in turn, in a fresh runtime,
/// until none is left to fail. Returns the result of that last call.
pub fn sweep(prepare: Prepare, operator: Operator) -> Result<Word, ObjectError> {
    sweep_with_optional_first(prepare, operator, None)
}

fn sweep_with_optional_first(
    prepare: Prepare,
    operator: Operator,
    optional_first: Option<Word>,
) -> Result<Word, ObjectError> {
    let mut failures = 0;
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = setup()?;
        let mut scope = Scope::new(&mut ctx);
        let arguments = prepare(&mut scope, &runtime)?;
        let words = arguments
            .iter()
            .map(|argument| scope.get(*argument).as_word())
            .collect::<Vec<_>>();
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = run(&mut scope, &runtime, operator, &words);
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if count == 0 && optional_first.is_some_and(|value| result == Ok(value)) {
            continue;
        }
        if result != Err(EXHAUSTED) {
            assert!(failures > 0);
            return result;
        }
        failures += 1;
    }
    Err(EXHAUSTED)
}

/// A symbol whose package was deleted and that names the class of a structure.
fn homeless_structure_name<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<Handle<'ctx>, ObjectError> {
    runtime.ensure_package(scope.context_mut(), "GONE")?;
    let name = scope.intern(runtime, "GONE", "HOMELESS")?;
    let name_word = scope.get(name).as_word();
    let package = ncl_object::symbol_package(scope.context(), name_word)?;
    let package = ncl_object::Package::from_word(package);
    assert!(runtime.delete_package(scope.context_mut(), package)?);
    let structure = runtime
        .class(scope.context_mut(), "STRUCTURE-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let name_word = scope.get(name).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        name_word,
        structure,
        Word::NIL,
        Word::fixnum(1),
    )?;
    runtime.define_class(scope.context_mut(), "HOMELESS".to_owned(), class)?;
    Ok(name)
}

#[test]
fn a_structure_class_name_in_a_deleted_package_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let name = homeless_structure_name(&mut scope, &runtime)?;
    let word = scope.get(name).as_word();
    let home = Datum::Word(word);

    assert!(run(&mut scope, &runtime, find_class_builtin, &[word]).is_err());
    let naming = [word, Word::fixnum(1)];
    assert!(run(&mut scope, &runtime, name_structure_class_builtin, &naming).is_err());
    assert!(superclasses_are_defined(&mut scope, &runtime, &[name]).is_err());
    assert!(defclass_superclass(&mut scope, &runtime, &[name]).is_err());

    let entries = build(&mut scope, &runtime, L(&[L(&[S("X"), home])]))?;
    assert!(specializers_with_classes(&mut scope, &runtime, entries).is_err());
    let entry = build(&mut scope, &runtime, L(&[S("X"), home, S("OLD")]))?;
    let entry = scope.get(entry).as_word();
    assert!(specializer_designator(scope.context_mut(), &runtime, entry).is_err());

    for form in [
        [C("DEFCLASS"), home, L(&[]), L(&[])],
        [C("DEFCLASS"), S("FRESH"), L(&[home]), L(&[])],
    ] {
        let form = build(&mut scope, &runtime, L(&form))?;
        let form = scope.get(form).as_word();
        assert!(run(&mut scope, &runtime, defclass_macro_builtin, &[form]).is_err());
    }
    let form = build(&mut scope, &runtime, L(&[C("DEFSTRUCT"), home]))?;
    let form = scope.get(form).as_word();
    assert!(run(&mut scope, &runtime, defstruct_macro_builtin, &[form]).is_err());
    Ok(())
}

#[test]
fn malformed_specializers_are_errors() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    for entries in [Datum::Word(NUMBER), L(&[Datum::Word(NUMBER)])] {
        let entries = build(&mut scope, &runtime, entries)?;
        assert!(specializers_with_classes(&mut scope, &runtime, entries).is_err());
    }
    for entry in [
        Datum::Word(NUMBER),
        L(&[S("X")]),
        L(&[S("X"), Datum::Word(NUMBER), S("OLD")]),
    ] {
        let entry = build(&mut scope, &runtime, entry)?;
        let entry = scope.get(entry).as_word();
        assert!(specializer_designator(scope.context_mut(), &runtime, entry).is_err());
    }
    assert!(is_universal_designator(scope.context(), NUMBER).is_err());

    let entries = build(&mut scope, &runtime, L(&[L(&[S("X"), C("INTEGER")])]))?;
    scope
        .context_mut()
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    let result = specializers_with_classes(&mut scope, &runtime, entries).map(|_| ());
    assert_eq!(result, Err(EXHAUSTED));
    Ok(())
}

#[test]
fn malformed_arguments_of_the_class_and_continuation_operators_are_errors()
-> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let name = build(&mut scope, &runtime, S("PROBE"))?;
    let name = scope.get(name).as_word();
    let unknown_layout = Word::fixnum(9999);
    let calls: [(Operator, &[Word]); 20] = [
        (clos_call_next_method_builtin, &[]),
        (clos_call_next_method_builtin, &[Word::NIL]),
        (clos_call_next_method_builtin, &[Word::NIL, Word::NIL]),
        (clos_call_next_method_builtin, &[NUMBER, NUMBER]),
        (clos_call_next_method_builtin, &[NUMBER, Word::NIL]),
        (clos_call_next_method_builtin, &[NUMBER, Word::NIL, NUMBER]),
        (clos_next_method_p_builtin, &[]),
        (find_class_builtin, &[]),
        (class_name_builtin, &[]),
        (class_name_builtin, &[NUMBER]),
        (set_class_name_builtin, &[]),
        (set_class_name_builtin, &[NUMBER, name]),
        (set_find_class_builtin, &[]),
        (set_find_class_builtin, &[NUMBER, Word::NIL]),
        (set_find_class_builtin, &[name, NUMBER]),
        (set_find_class_builtin, &[Word::TRUE, Word::NIL]),
        (name_structure_class_builtin, &[]),
        (name_structure_class_builtin, &[name, name]),
        (name_structure_class_builtin, &[NUMBER, unknown_layout]),
        (name_structure_class_builtin, &[name, unknown_layout]),
    ];
    for (index, (operator, words)) in calls.into_iter().enumerate() {
        assert!(
            run(&mut scope, &runtime, operator, words).is_err(),
            "call {index}"
        );
    }
    assert!(class_designator(scope.context_mut(), &runtime, NUMBER).is_err());
    assert!(string_word_to_string(scope.context(), NUMBER).is_err());
    Ok(())
}

/// Whether selecting among `entries` fails for a call with the argument 1, in
/// the order that `property` records, and so does the selection for the groups
/// of a method combination in the order `positions`.
fn selections_fail(
    property: Option<Datum<'_>>,
    positions: &[usize],
    entries: &[Datum<'_>],
) -> Result<(bool, bool), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let name = build(&mut scope, &runtime, S("PROBE"))?;
    if let Some(property) = property {
        let key = build(&mut scope, &runtime, S(ARGUMENT_PRECEDENCE_KEY_NAME))?;
        let property = build(&mut scope, &runtime, property)?;
        set_symbol_plist_property(&mut scope, &runtime, name, key, property)?;
    }
    let arguments = scope.root_many(&[Local::from_word(Word::fixnum(1))]);
    let entries = build(&mut scope, &runtime, L(entries))?;
    let entries = dispatch_list_to_handles(&mut scope, entries)?;
    let methods = lib_dispatch_selection::applicable_entries(
        &mut scope, &runtime, name, &arguments, &entries,
    )
    .is_err();
    let no_groups = build(&mut scope, &runtime, L(&[]))?;
    let groups = lib_dispatch_custom_groups::select_custom_method_groups(
        &mut scope,
        &runtime,
        no_groups,
        &lib_dispatch_custom_groups::CustomMethodCandidates {
            arguments: &arguments,
            entries: &entries,
            precedence: positions,
        },
        &mut BuiltinFunctionCaller,
        &mut MultipleValues::new(),
    )
    .is_err();
    Ok((methods, groups))
}

#[test]
fn malformed_method_entries_and_precedence_orders_are_errors() -> Result<(), ObjectError> {
    const MALFORMED: Datum<'static> = Datum::Word(NUMBER);
    let nil = L(&[]);
    let entry = |specializers| [specializers, nil, nil, nil, nil];
    let universal = entry(L(&[L(&[S("X"), C("T")])]));
    let unknown = entry(L(&[L(&[S("X"), MALFORMED])]));

    assert_eq!(
        selections_fail(None, &[], &[L(&universal)])?,
        (false, false)
    );
    assert_eq!(selections_fail(None, &[], &[L(&unknown)])?, (true, true));
    assert_eq!(selections_fail(None, &[], &[nil])?, (true, true));
    // An order that is not a list, and one that names a second parameter.
    assert_eq!(
        selections_fail(Some(MALFORMED), &[], &[L(&universal)])?,
        (true, false)
    );
    let second = Some(L(&[Datum::Word(Word::fixnum(1))]));
    assert_eq!(
        selections_fail(second, &[1], &[L(&universal)])?,
        (true, true)
    );
    Ok(())
}

#[test]
fn a_method_combination_call_needs_a_generic_function_and_its_order() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let combination_name = build(&mut scope, &runtime, S("COMBINED"))?;
    let nil = L(&[]);
    for (key, value) in [
        (METHOD_COMBINATION_FUNCTION_KEY_NAME, S("HELPER")),
        (
            METHOD_COMBINATION_DEFINITION_KEY_NAME,
            L(&[C("DEFINE-METHOD-COMBINATION"), S("COMBINED"), nil, nil]),
        ),
    ] {
        let key = build(&mut scope, &runtime, S(key))?;
        let value = build(&mut scope, &runtime, value)?;
        set_symbol_plist_property(&mut scope, &runtime, combination_name, key, value)?;
    }
    let ordered = build(&mut scope, &runtime, C("CLASS-NAME"))?;
    let key = build(&mut scope, &runtime, S(ARGUMENT_PRECEDENCE_KEY_NAME))?;
    let number = build(&mut scope, &runtime, Datum::Word(NUMBER))?;
    set_symbol_plist_property(&mut scope, &runtime, ordered, key, number)?;
    let unbound = build(&mut scope, &runtime, S("UNBOUND"))?;

    let combination_options = build(&mut scope, &runtime, nil)?;
    let arguments = scope.root_many(&[]);
    for generic_name in [unbound, ordered] {
        let dispatch = lib_dispatch_custom::CustomMethodCombinationDispatch {
            generic_name,
            combination_name,
            combination_options,
            arguments: &arguments,
            argument_list: combination_options,
        };
        let result = lib_dispatch_custom::dispatch_custom_method_combination(
            &mut scope,
            &runtime,
            &dispatch,
            &mut MultipleValues::new(),
        );
        assert!(result.is_err());
    }
    Ok(())
}

#[test]
fn method_combination_definitions_report_each_failed_allocation() -> Result<(), ObjectError> {
    let long: Prepare = |scope, runtime| {
        let primary = [
            S("PRIMARY"),
            L(&[]),
            K("REQUIRED"),
            Datum::Word(Word::TRUE),
            K("ORDER"),
            K("MOST-SPECIFIC-LAST"),
        ];
        let form = [
            C("DEFINE-METHOD-COMBINATION"),
            S("COMBINED"),
            L(&[C("&OPTIONAL"), S("SCALE")]),
            L(&[L(&[S("BEFORE"), L(&[K("BEFORE")])]), L(&primary)]),
            L(&[K("ARGUMENTS"), S("A")]),
            L(&[K("GENERIC-FUNCTION"), S("GENERIC")]),
            L(&[C("LIST"), S("SCALE"), S("A"), S("GENERIC"), S("BEFORE")]),
            S("PRIMARY"),
        ];
        let form = build(scope, runtime, L(&form))?;
        Ok(scope.root_many(&[Local::from_word(scope.get(form).as_word())]))
    };
    let short: Prepare = |scope, runtime| {
        let form = [
            C("DEFINE-METHOD-COMBINATION"),
            S("COMBINED"),
            K("OPERATOR"),
            C("LIST"),
            K("IDENTITY-WITH-ONE-ARGUMENT"),
            Datum::Word(Word::TRUE),
        ];
        let form = build(scope, runtime, L(&form))?;
        Ok(scope.root_many(&[Local::from_word(scope.get(form).as_word())]))
    };
    for prepare in [long, short] {
        assert!(
            sweep(
                prepare,
                lib_method_combination_macro::define_method_combination_macro_builtin
            )?
            .is_cons()
        );
    }
    Ok(())
}

#[test]
fn naming_a_class_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let removed: Prepare = |scope, runtime| {
        let name = build(scope, runtime, S("PROBE"))?;
        Ok(scope.root_many(&[
            Local::from_word(scope.get(name).as_word()),
            Local::from_word(Word::NIL),
        ]))
    };
    assert_eq!(sweep(removed, set_find_class_builtin)?, Word::NIL);

    let structure: Prepare = |scope, runtime| {
        let form = build(scope, runtime, L(&[C("DEFSTRUCT"), S("PROBE")]))?;
        let form = scope.get(form).as_word();
        run(scope, runtime, defstruct_macro_builtin, &[form])?;
        let name = build(scope, runtime, S("PROBE"))?;
        let word = scope.get(name).as_word();
        let layout = runtime
            .structure_layout_for_symbol(scope.context(), word)
            .ok_or(ObjectError::Layout)?;
        let layout = Word::fixnum(i64::from(layout.as_u32()));
        Ok(scope.root_many(&[Local::from_word(word), Local::from_word(layout)]))
    };
    assert_eq!(sweep(structure, name_structure_class_builtin)?, Word::NIL);
    Ok(())
}

#[test]
fn making_an_instance_reports_each_failed_allocation() -> Result<(), ObjectError> {
    const NAME: Word = Word::fixnum(431);
    let arguments: Prepare = |scope, runtime| {
        let descriptor = ncl_object::make_simple_vector(scope.context_mut(), runtime, &[NAME])?;
        let slots = ncl_object::make_simple_vector(scope.context_mut(), runtime, &[descriptor])?;
        let class = make_class(
            scope.context_mut(),
            runtime,
            Word::NIL,
            Word::NIL,
            slots,
            Word::NIL,
        )?;
        Ok(scope.root_many(&[class, NAME, NUMBER].map(Local::from_word)))
    };
    let make: Operator = |ctx, runtime, args, _| {
        let function = runtime
            .function(ctx, COMMON_LISP, "MAKE-INSTANCE")
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let instance = runtime.call_builtin(ctx, function, args.as_slice())?;
        slot_ref(ctx, Instance::from_word(instance), 0)
    };
    assert_eq!(sweep_with_optional_first(arguments, make, Some(NUMBER))?, NUMBER);
    Ok(())
}

/// Registration makes the packages, then the generation of the classes, then
/// the classes.
#[test]
fn registration_reports_a_failed_allocation_before_the_classes() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = register(&runtime, &mut ctx);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        assert_eq!(result, Err(EXHAUSTED), "after {count} allocations");
        if runtime.class(&mut ctx, "T").is_some() {
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(EXHAUSTED)
}

#[path = "metaobject_malformed_tests.rs"]
mod metaobject_malformed_tests;
