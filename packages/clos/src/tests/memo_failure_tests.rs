//! A class memo and the list of classes with instances report a malformed word
//! and a failed allocation as errors.

use super::class_memo_tests::class_with_slot;
use super::metaobject_failure_tests::{run, setup, sweep};
use super::*;

const KIND: &str = "%CLASS-MEMO-FAILURE-TEST";
/// Neither a list nor a vector.
const NUMBER: Word = Word::fixnum(5);

fn prepare_class<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let class = class_with_slot(scope, runtime, Word::NIL, Word::fixnum(601))?;
    let class = scope.get(class).as_word();
    Ok(root_words(scope, &[class]))
}

/// The car of a value that the memo of the class has, which is a new list when
/// it is computed.
fn remembered(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let class = scope.root(Local::from_word(args.required(0)?));
    let generics = ["SHARED-INITIALIZE"];
    let value = class_memo(&mut scope, runtime, KIND, &generics, class, |scope| {
        let words = root_words(scope, &[NUMBER]);
        scope.make_list(runtime, &words)
    })?;
    car(scope.context(), scope.get(value).as_word())
}

fn remember<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
) -> Result<Word, ObjectError> {
    let class = scope.get(class).as_word();
    run(scope, runtime, remembered, &[class])
}

/// Stores a vector of `words` as the memo, or `NUMBER` without words.
fn store_memo(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    words: Option<&[Word]>,
) -> Result<(), ObjectError> {
    let memo = if let Some(words) = words {
        let words = root_words(scope, words);
        scope.make_simple_vector(runtime, &words)?
    } else {
        scope.root(Local::from_word(NUMBER))
    };
    let key = memo_key(scope, runtime, KIND)?;
    set_symbol_plist_property(scope, runtime, key, key, memo)
}

#[test]
fn a_failed_allocation_leaves_no_memo_and_no_accepted_class() {
    assert_eq!(sweep(prepare_class, remembered), Ok(NUMBER));
    assert!(sweep(prepare_class, allocate_instance_builtin).is_ok());
}

#[test]
fn a_malformed_memo_is_an_error_and_a_short_one_is_replaced() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let class = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(602))?;
    assert_eq!(remember(&mut scope, &runtime, class), Ok(NUMBER));

    store_memo(&mut scope, &runtime, None)?;
    assert_eq!(
        remember(&mut scope, &runtime, class),
        Err(ObjectError::TypeError)
    );
    store_memo(&mut scope, &runtime, Some(&[NUMBER; 5]))?;
    assert_eq!(
        remember(&mut scope, &runtime, class),
        Err(ObjectError::TypeError)
    );

    store_memo(&mut scope, &runtime, Some(&[NUMBER; 3]))?;
    assert_eq!(remember(&mut scope, &runtime, class), Ok(NUMBER));
    let key = memo_key(&mut scope, &runtime, KIND)?;
    let key = scope.get(key).as_word();
    let mut words = stored_memo(scope.context(), key)?;
    let entry = words.last_mut().ok_or(ObjectError::Layout)?;
    *entry = NUMBER;
    store_memo(&mut scope, &runtime, Some(&words))?;
    assert_eq!(
        remember(&mut scope, &runtime, class),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn memo_lookup_rejects_incomplete_entries_and_changed_registries() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let cell = scope.make_cons(&runtime, nil, nil)?;
    let symbol = scope.intern(&runtime, "NCL", "%TEST-MEMO-SYMBOL")?;
    let key = scope.intern(&runtime, "NCL", "%TEST-MEMO-KEY")?;
    let other = scope.intern(&runtime, "NCL", "%TEST-MEMO-OTHER")?;
    let value = scope.root::<Word>(Local::from_word(NUMBER));
    set_symbol_plist_property(&mut scope, &runtime, symbol, key, value)?;
    set_symbol_plist_property(&mut scope, &runtime, symbol, other, nil)?;
    let [cell, symbol, key, other] = [cell, symbol, key, other].map(|h| scope.get(h).as_word());
    assert_eq!(plist_value(scope.context(), symbol, key)?, NUMBER);
    assert_eq!(
        plist_value(scope.context(), symbol, Word::fixnum(42))?,
        Word::NIL
    );
    assert_eq!(plist_value(scope.context(), symbol, other)?, Word::NIL);
    assert!(current_memo_entries(scope.context(), &[], 0)?.is_none());
    assert!(current_memo_entries(scope.context(), &[cell, Word::NIL, key], 1)?.is_none());
    assert!(current_memo_entries(scope.context(), &[cell, Word::TRUE, key], 0)?.is_none());
    assert!(
        current_memo_entries(
            scope.context(),
            &[cell, Word::NIL, key, symbol, Word::NIL],
            1
        )?
        .is_none()
    );
    assert!(class_definition(scope.context(), NUMBER).is_none());
    assert_eq!(find_memo_value(scope.context(), &[], NUMBER)?, None);
    let empty = scope.root_many(&[]);
    let empty = scope.make_simple_vector(&runtime, &empty)?;
    let empty = scope.get(empty).as_word();
    assert_eq!(
        find_memo_value(scope.context(), &[[NUMBER, empty]], NUMBER),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn boundary_malformed_memo_properties_and_generation_are_errors() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let symbol = scope.intern(&runtime, "NCL", "%BROKEN-MEMO-PROPERTY")?;
    let key = scope.intern(&runtime, "NCL", "%BROKEN-MEMO-KEY")?;
    let number = scope.root::<Word>(Local::from_word(NUMBER));
    let symbol_word = scope.get(symbol).as_word();
    let key_word = scope.get(key).as_word();
    assert!(plist_value(scope.context(), NUMBER, key_word).is_err());
    ncl_object::set_symbol_plist(scope.context_mut(), symbol_word, NUMBER)?;
    assert!(plist_value(scope.context(), symbol_word, key_word).is_err());
    let malformed = scope.make_cons(&runtime, key, number)?;
    let malformed_word = scope.get(malformed).as_word();
    ncl_object::set_symbol_plist(scope.context_mut(), symbol_word, malformed_word)?;
    assert!(plist_value(scope.context(), symbol_word, key_word).is_err());
    assert!(plist_value(scope.context(), symbol_word, NUMBER).is_err());
    assert!(current_memo_entries(scope.context(), &[NUMBER, Word::NIL, key_word], 0).is_err());
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let cell = scope.make_cons(&runtime, nil, nil)?;
    let cell_word = scope.get(cell).as_word();
    assert!(
        current_memo_entries(
            scope.context(),
            &[cell_word, Word::NIL, key_word, NUMBER, Word::NIL],
            1
        )
        .is_err()
    );
    Ok(())
}
