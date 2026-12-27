//! Tests for `SORT` and `STABLE-SORT`.

use std::sync::atomic::{AtomicUsize, Ordering};

use ncl_arrays::ArrayOptions;
use ncl_object::{
    Arity, ArrayElementType, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionObject, LambdaList, MultipleValues,
    ObjectError, Parameter, ParameterType, Runtime, ThreadContext, Word,
};

type Predicate = for<'a> fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'a>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;

const TWO: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("LEFT"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("RIGHT"),
        ty: ParameterType::Any,
    },
];
const ONE: &[Parameter] = &[Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
}];

static CALLS: AtomicUsize = AtomicUsize::new(0);

fn boolean(values: &mut MultipleValues, value: bool) -> Word {
    values.clear();
    if value { Word::TRUE } else { Word::NIL }
}

fn fixnum(word: Word) -> Result<i64, ObjectError> {
    word.as_fixnum().ok_or(ObjectError::TypeError)
}

fn less(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let less = fixnum(args.required(0)?)? < fixnum(args.required(1)?)?;
    Ok(boolean(values, less))
}

fn counting_less(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    CALLS.fetch_add(1, Ordering::Relaxed);
    less(ctx, runtime, args, values)
}

/// Fails as soon as it sees the element 0.
fn less_until_zero(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if fixnum(args.required(0)?)? == 0 || fixnum(args.required(1)?)? == 0 {
        return Err(ObjectError::UndefinedFunction);
    }
    less(ctx, runtime, args, values)
}

fn character_less(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let left = args.required(0)?.as_character();
    let right = args.required(1)?.as_character();
    Ok(boolean(values, left < right))
}

/// Compares the cars of two boxes, allocating while both are held.
fn allocating_box_less(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let boxes = [args.required(0)?, args.required(1)?];
    ncl_object::with_roots(ctx, &boxes, |ctx, roots| {
        ncl_object::make_cons(ctx, runtime, Word::NIL, Word::NIL)?;
        let [left, right] = [0, 1].map(|index| {
            let root = roots.get(index).ok_or(ObjectError::Layout)?;
            fixnum(ncl_object::car(ctx, **root)?)
        });
        Ok(boolean(values, left? < right?))
    })
}

/// A fresh box holding the car of a record.
fn allocating_key(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let key = ncl_object::car(ctx, args.required(0)?)?;
    values.clear();
    ncl_object::make_cons(ctx, runtime, key, Word::NIL)
}

/// Turns the tail of a cons element into a number, which shortens the list that
/// the element is.
fn truncating(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    for index in 0..2 {
        let element = args.required(index)?;
        if element.is_cons() {
            ncl_object::rplacd(ctx, element, Word::fixnum(0))?;
        }
    }
    Ok(boolean(values, false))
}

struct Fixture {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Fixture {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_lib_sequences::register(&runtime, &mut ctx)?;
        Ok(Self { runtime, ctx })
    }

    fn function(
        &mut self,
        name: &'static str,
        parameters: &'static [Parameter],
        implementation: Predicate,
    ) -> Result<Word, ObjectError> {
        let arity = u8::try_from(parameters.len()).map_err(|_| ObjectError::Layout)?;
        Ok(self
            .runtime
            .register_builtin(
                &mut self.ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new(name)),
                BuiltinImplementation::direct(
                    Builtin {
                        lambda_list: LambdaList::fixed(parameters),
                        convention: BuiltinConvention::Direct(Arity::exact(arity)),
                    },
                    implementation,
                ),
            )?
            .as_word())
    }

    fn call(&mut self, name: &str, args: &[Word]) -> Result<Word, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let runtime = &self.runtime;
        ncl_object::with_roots(&mut self.ctx, args, |ctx, roots| {
            let args = roots.iter().map(|root| **root).collect::<Vec<_>>();
            runtime.call_builtin(ctx, function, &args)
        })
    }

    fn list(&mut self, values: &[Word]) -> Result<Word, ObjectError> {
        let mut result = Word::NIL;
        for &value in values.iter().rev() {
            result = ncl_object::make_cons(&mut self.ctx, &self.runtime, value, result)?;
        }
        Ok(result)
    }

    fn elements(&self, mut list: Word) -> Result<Vec<Word>, ObjectError> {
        let mut values = Vec::new();
        while list.is_cons() {
            values.push(ncl_object::car(&self.ctx, list)?);
            list = ncl_object::cdr(&self.ctx, list)?;
        }
        Ok(values)
    }
}

fn fixnums(values: &[i64]) -> Vec<Word> {
    values.iter().copied().map(Word::fixnum).collect()
}

#[test]
fn sort_calls_the_predicate_n_log_n_times() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let less = fixture.function("SORT-COUNTING-LESS", TWO, counting_less)?;
    let length = 1024;
    let expected = fixnums(&(0..length).collect::<Vec<_>>());
    let ascending = (0..length).collect::<Vec<_>>();
    let descending = (0..length).rev().collect::<Vec<_>>();
    let scattered = (0..length).map(|i| i * 421 % length).collect::<Vec<_>>();
    for input in [ascending, descending, scattered] {
        let list = fixture.list(&fixnums(&input))?;
        CALLS.store(0, Ordering::Relaxed);
        let sorted = fixture.call("SORT", &[list, less])?;
        let calls = CALLS.load(Ordering::Relaxed);
        assert!(calls <= 1024 * 10, "{calls} predicate calls");
        assert_eq!(fixture.elements(sorted)?, expected);
    }
    Ok(())
}

#[test]
fn stable_sort_keeps_the_order_of_equal_keys_in_a_long_sequence() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let less = fixture.function("SORT-LESS", TWO, less)?;
    let car = fixture
        .runtime
        .function(&mut fixture.ctx, "COMMON-LISP", "CAR")
        .ok_or(ObjectError::UndefinedFunction)?;
    let package = fixture
        .runtime
        .find_package(&fixture.ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (key, _) = ncl_object::Package::from_word(package).intern(
        &mut fixture.ctx,
        &fixture.runtime,
        "KEY",
    )?;
    let mut records = Vec::new();
    for tag in 0..101 {
        records.push(ncl_object::make_cons(
            &mut fixture.ctx,
            &fixture.runtime,
            Word::fixnum(tag % 3),
            Word::fixnum(tag),
        )?);
    }
    let list = fixture.list(&records)?;
    let sorted = fixture.call("STABLE-SORT", &[list, less, key, car])?;
    let mut expected = records.clone();
    expected.sort_by_key(|record| {
        ncl_object::car(&fixture.ctx, *record)
            .map(Word::as_fixnum)
            .ok()
    });
    assert_eq!(fixture.elements(sorted)?, expected);
    Ok(())
}

#[test]
fn a_failing_predicate_leaves_the_sequence_unchanged() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let failing = fixture.function("SORT-LESS-UNTIL-ZERO", TWO, less_until_zero)?;
    let values = fixnums(&[4, 3, 2, 1, 0]);
    let list = fixture.list(&values)?;
    assert_eq!(
        fixture.call("SORT", &[list, failing]),
        Err(ObjectError::UndefinedFunction)
    );
    assert_eq!(fixture.elements(list)?, values);
    let vector = ncl_object::make_simple_vector(&mut fixture.ctx, &fixture.runtime, &values)?;
    assert_eq!(
        fixture.call("STABLE-SORT", &[vector, failing]),
        Err(ObjectError::UndefinedFunction)
    );
    for (index, value) in values.iter().enumerate() {
        assert_eq!(
            ncl_object::simple_vector_ref(&fixture.ctx, vector, index)?,
            *value
        );
    }
    Ok(())
}

#[test]
fn a_list_shortened_by_the_predicate_signals_an_error() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let truncating = fixture.function("SORT-TRUNCATING", TWO, truncating)?;
    let list = fixture.list(&fixnums(&[1, 2, 3]))?;
    ncl_object::rplaca(&mut fixture.ctx, list, list)?;
    assert!(fixture.call("SORT", &[list, truncating]).is_err());
    Ok(())
}

#[test]
fn sort_writes_strings_bit_vectors_and_only_the_active_part_of_a_vector() -> Result<(), ObjectError>
{
    let mut fixture = Fixture::new()?;
    let less = fixture.function("SORT-LESS", TWO, less)?;
    let character_less = fixture.function("SORT-CHARACTER-LESS", TWO, character_less)?;

    let string =
        ncl_object::make_string(&mut fixture.ctx, &fixture.runtime, &['c', 'a', 'd', 'b'])?;
    let sorted = fixture.call("SORT", &[string, character_less])?;
    for (index, expected) in ['a', 'b', 'c', 'd'].into_iter().enumerate() {
        assert_eq!(
            ncl_object::string_ref(&fixture.ctx, sorted, index)?,
            expected
        );
    }

    for (element_type, fill_pointer, input, expected) in [
        (ArrayElementType::Bit, None, [1, 0, 1, 0], [0, 0, 1, 1]),
        (ArrayElementType::T, Some(3), [3, 2, 1, 0], [1, 2, 3, 0]),
    ] {
        let array = ncl_arrays::make_array(
            &mut fixture.ctx,
            &fixture.runtime,
            &[4],
            ArrayOptions {
                element_type,
                initial_element: Word::fixnum(0),
                adjustable: true,
                fill_pointer,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?;
        for (index, value) in input.into_iter().enumerate() {
            ncl_arrays::array_row_major_set(&mut fixture.ctx, array, index, Word::fixnum(value))?;
        }
        let sorted = fixture.call("SORT", &[array, less])?;
        for (index, value) in expected.into_iter().enumerate() {
            assert_eq!(
                ncl_arrays::array_row_major_ref(&fixture.ctx, sorted, index)?,
                Word::fixnum(value)
            );
        }
    }
    Ok(())
}

#[test]
fn sort_keeps_elements_and_keys_across_collections() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let mut less = fixture.function("SORT-ALLOCATING-BOX-LESS", TWO, allocating_box_less)?;
    let less_root = ncl_object::push_root(&mut fixture.ctx, &mut less);
    let mut key_function = fixture.function("SORT-ALLOCATING-KEY", ONE, allocating_key)?;
    let key_root = ncl_object::push_root(&mut fixture.ctx, &mut key_function);
    let package = fixture
        .runtime
        .find_package(&fixture.ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (mut key, _) = ncl_object::Package::from_word(package).intern(
        &mut fixture.ctx,
        &fixture.runtime,
        "KEY",
    )?;
    let keyword_root = ncl_object::push_root(&mut fixture.ctx, &mut key);
    let mut list = Word::NIL;
    let list_root = ncl_object::push_root(&mut fixture.ctx, &mut list);
    for tag in 0..16 {
        let record = ncl_object::make_cons(
            &mut fixture.ctx,
            &fixture.runtime,
            Word::fixnum(tag * 7 % 16),
            Word::NIL,
        )?;
        list = ncl_object::make_cons(&mut fixture.ctx, &fixture.runtime, record, list)?;
    }

    fixture.ctx.set_gc_stress(true);
    fixture.ctx.set_strict_forwarding(true);
    let sorted = fixture.call("SORT", &[list, less, key, key_function])?;
    fixture.ctx.set_gc_stress(false);
    fixture.ctx.set_strict_forwarding(false);

    assert_eq!(sorted, list);
    let keys = fixture
        .elements(sorted)?
        .into_iter()
        .map(|record| ncl_object::car(&fixture.ctx, record))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(keys, fixnums(&(0..16).collect::<Vec<_>>()));
    for root in [list_root, keyword_root, key_root, less_root] {
        assert!(ncl_object::pop_root(&mut fixture.ctx, root));
    }
    Ok(())
}
