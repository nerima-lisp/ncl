//! A pathname that refers to itself, saved to an image and loaded back, gives a
//! value or an error on every path that reads its slots.

use std::sync::mpsc;
use std::time::Duration;

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, FunctionObject,
    HeapRootedWord, Instance, MultipleValues, ObjectError, Runtime, ThreadContext, Word, car, cdr,
    instance_offset, make_cons, make_string, slot_ref, slot_set,
};

/// The namestring, the version, and the type-only mark.
const SLOTS: usize = 3;
const DEADLINE: Duration = Duration::from_secs(120);

type Failure = Box<dyn std::error::Error>;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Direct,
    ThroughList,
}

fn setup() -> Result<(Runtime, ThreadContext), Failure> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_object::register(&mut ctx, &runtime)?;
    ncl_stdlib::register_all(&mut ctx, &runtime)?;
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("no function {name}"));
    BuiltinFunctionCaller.call_function(
        ctx,
        runtime,
        FunctionDesignator::Function(FunctionObject::try_from(function)?),
        FunctionArguments::new(arguments),
        &mut MultipleValues::new(),
    )
}

/// Two pathnames of the same shape, each referring to itself in `slot`.
fn image(slot: usize, shape: Shape) -> Result<Vec<u8>, Failure> {
    let (runtime, mut ctx) = setup()?;
    let mut roots = Vec::new();
    for _ in 0..2 {
        let text = string(&mut ctx, &runtime, "a/b")?;
        let path = call(&mut ctx, &runtime, "PATHNAME", &[text])?;
        let path = HeapRootedWord::new(&ctx, path)?;
        let value = match shape {
            Shape::Direct => path.get(),
            Shape::ThroughList => make_cons(&mut ctx, &runtime, path.get(), Word::NIL)?,
        };
        slot_set(&mut ctx, Instance::from_word(path.get()), slot, value)?;
        roots.push(path);
    }
    let words: Vec<Word> = roots.iter().map(HeapRootedWord::get).collect();
    Ok(ncl_image::save(&runtime, &mut ctx, &words, &[])?)
}

/// The loaded roots are two pathnames that still refer to themselves in `slot`.
fn assert_restored(
    ctx: &ThreadContext,
    paths: [&HeapRootedWord; 2],
    slot: usize,
    shape: Shape,
) -> Result<(), ObjectError> {
    let [left, right] = paths;
    assert_ne!(left.get(), right.get(), "two pathnames");
    for path in [left, right] {
        let value = slot_ref(ctx, Instance::from_word(path.get()), slot)?;
        let referred = match shape {
            Shape::Direct => value,
            Shape::ThroughList => {
                assert_eq!(cdr(ctx, value)?, Word::NIL, "slot {slot} {shape:?}");
                car(ctx, value)?
            }
        };
        assert_eq!(referred, path.get(), "slot {slot} {shape:?}");
    }
    Ok(())
}

/// An entry under the first pathname is found by both.
fn assert_tables_find(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    paths: [&HeapRootedWord; 2],
    label: &str,
) -> Result<(), ObjectError> {
    let [first, _] = paths;
    for test in [HashTest::Equal, HashTest::Equalp] {
        let table = HashTable::new(ctx, runtime, test, Weakness::None)?;
        let table = HeapRootedWord::new(ctx, table.as_word())?;
        HashTable::from_word(table.get()).insert(ctx, runtime, first.get(), Word::fixnum(1))?;
        for key in paths {
            assert_eq!(
                HashTable::from_word(table.get()).get(ctx, key.get()),
                Ok(Some(Word::fixnum(1))),
                "{label}: {test:?} table"
            );
        }
    }
    Ok(())
}

/// Each path that takes pathnames, and whether it gives a value (`true`) or an
/// error for the loaded pair.
fn walk(slot: usize, shape: Shape, adopt_class: bool) -> Result<Vec<(String, bool)>, Failure> {
    let bytes = image(slot, shape)?;
    let (runtime, mut ctx) = setup()?;
    let roots = ncl_image::load(&bytes, &runtime, &mut ctx)?.roots;
    let roots = roots
        .into_iter()
        .map(|word| HeapRootedWord::new(&ctx, word))
        .collect::<Result<Vec<_>, _>>()?;
    let [left, right] = roots.as_slice() else {
        panic!("two roots");
    };
    assert_restored(&ctx, [left, right], slot, shape)?;
    if adopt_class {
        // The image carries its own copy of the class, so give the loaded
        // pathnames the class of this runtime to reach the pathname functions.
        for path in [left, right] {
            let class = runtime
                .class(&mut ctx, "PATHNAME")
                .ok_or(ObjectError::Layout)?;
            ctx.write_object_slot(path.get(), instance_offset::CLASS, class)?;
        }
    }
    let label = format!("slot {slot} {shape:?} adopt_class={adopt_class}");
    let mut outcomes = Vec::new();
    let mut record = |name: &str, result: Result<(), String>| {
        eprintln!("{label}: {name}: {result:?}");
        outcomes.push((name.to_owned(), result.is_ok()));
    };

    for (name, arity) in [
        ("EQUAL", 2),
        ("EQUALP", 2),
        ("SXHASH", 1),
        ("PATHNAMEP", 1),
        ("PRIN1-TO-STRING", 1),
        ("PRINC-TO-STRING", 1),
        ("NAMESTRING", 1),
        ("HOST-NAMESTRING", 1),
        ("DIRECTORY-NAMESTRING", 1),
        ("FILE-NAMESTRING", 1),
        ("PARSE-NAMESTRING", 1),
        ("MERGE-PATHNAMES", 2),
        ("PATHNAME-VERSION", 1),
        ("PATHNAME-DIRECTORY", 1),
        ("PATHNAME-NAME", 1),
        ("PATHNAME-TYPE", 1),
        ("WILD-PATHNAME-P", 1),
        ("PATHNAME-MATCH-P", 2),
        ("ENOUGH-NAMESTRING", 2),
        ("TRANSLATE-LOGICAL-PATHNAME", 1),
        ("PROBE-FILE", 1),
    ] {
        eprintln!("{label}: {name}");
        let arguments = [left.get(), right.get()];
        let result = call(&mut ctx, &runtime, name, &arguments[..arity]);
        if matches!(name, "EQUAL" | "EQUALP") {
            assert_eq!(result, Ok(Word::TRUE), "{label}: {name}");
        }
        record(name, result.map(drop).map_err(|error| format!("{error:?}")));
    }

    let control = string(&mut ctx, &runtime, "~A")?;
    let result = call(
        &mut ctx,
        &runtime,
        "FORMAT",
        &[Word::NIL, control, left.get()],
    );
    record(
        "FORMAT ~A",
        result.map(drop).map_err(|error| format!("{error:?}")),
    );

    assert_eq!(
        call(&mut ctx, &runtime, "SXHASH", &[left.get()])?,
        call(&mut ctx, &runtime, "SXHASH", &[right.get()])?,
        "{label}: SXHASH"
    );
    assert_tables_find(&mut ctx, &runtime, [left, right], &label)?;
    Ok(outcomes)
}

/// Run `check` and fail when it does not finish, so that a path that loops
/// forever is reported as a failure.
fn within_deadline(check: fn() -> Result<(), Failure>) {
    let (done, finished) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = check().map_err(|failure| failure.to_string());
        // The receiver is gone only after the deadline has failed the test.
        drop(done.send(result));
    });
    match finished.recv_timeout(DEADLINE) {
        Ok(result) => assert_eq!(result, Ok(())),
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("not finished within {DEADLINE:?}"),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
    }
}

#[test]
fn loaded_self_referential_pathnames_give_a_value_or_an_error() {
    within_deadline(|| {
        for slot in 0..SLOTS {
            for shape in [Shape::Direct, Shape::ThroughList] {
                for adopt_class in [false, true] {
                    walk(slot, shape, adopt_class)?;
                }
            }
        }
        Ok(())
    });
}

#[test]
fn self_and_mutually_referential_keys_hash_alike() {
    within_deadline(|| {
        let (runtime, mut ctx) = setup()?;
        let mut paths = Vec::new();
        for _ in 0..3 {
            let text = string(&mut ctx, &runtime, "a/b")?;
            let path = call(&mut ctx, &runtime, "PATHNAME", &[text])?;
            paths.push(HeapRootedWord::new(&ctx, path)?);
        }
        let [own, first, second] = paths.as_slice() else {
            panic!("three pathnames");
        };
        for (path, next) in [(own, own), (first, second), (second, first)] {
            slot_set(&mut ctx, Instance::from_word(path.get()), 1, next.get())?;
        }
        for name in ["EQUAL", "EQUALP"] {
            let equal = call(&mut ctx, &runtime, name, &[own.get(), first.get()]);
            assert_eq!(equal, Ok(Word::TRUE), "{name}");
        }
        assert_eq!(
            call(&mut ctx, &runtime, "SXHASH", &[own.get()])?,
            call(&mut ctx, &runtime, "SXHASH", &[first.get()])?,
        );
        for test in [HashTest::Equal, HashTest::Equalp] {
            let table = HashTable::new(&mut ctx, &runtime, test, Weakness::None)?;
            let table = HeapRootedWord::new(&ctx, table.as_word())?;
            HashTable::from_word(table.get()).insert(
                &mut ctx,
                &runtime,
                own.get(),
                Word::fixnum(7),
            )?;
            assert_eq!(
                HashTable::from_word(table.get()).get(&mut ctx, first.get()),
                Ok(Some(Word::fixnum(7))),
                "{test:?}"
            );
        }
        Ok(())
    });
}
