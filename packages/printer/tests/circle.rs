#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! Which objects `*print-circle*` labels.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, HeapRootedWord, Package, Runtime, ThreadContext, Word, cdr, make_cons,
    make_simple_vector, make_string, make_structure, rplaca, rplacd, structure_set,
};
use ncl_printer::{PrintError, PrintOptions, StringSink, write};

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

fn render(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: &HeapRootedWord,
    options: &PrintOptions,
) -> Result<String, PrintError> {
    let mut sink = StringSink::new();
    write(ctx, runtime, object.get(), &mut sink, options)?;
    Ok(sink.into_string())
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, items: &[&HeapRootedWord]) -> HeapRootedWord {
    let list = HeapRootedWord::new(ctx, Word::NIL).unwrap();
    for item in items.iter().rev() {
        let cell = make_cons(ctx, runtime, item.get(), list.get()).unwrap();
        list.set(cell);
    }
    list
}

/// An array of `dimensions` whose elements are all one list, `(1)`.
fn array_of_one_list(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    dimensions: &[usize],
    fill_pointer: Option<usize>,
) -> HeapRootedWord {
    let one = HeapRootedWord::new(ctx, Word::fixnum(1)).unwrap();
    let part = list(runtime, ctx, &[&one]);
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: part.get(),
        adjustable: true,
        fill_pointer,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let array = make_array(ctx, runtime, dimensions, options).unwrap();
    HeapRootedWord::new(ctx, array).unwrap()
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: a shared string is a shared object.
fn a_shared_string_has_a_label() {
    let (runtime, mut ctx) = context();
    let text = make_string(&mut ctx, &runtime, &['a', 'b']).unwrap();
    let text = HeapRootedWord::new(&ctx, text).unwrap();
    let twice = list(&runtime, &mut ctx, &[&text, &text]);
    for (circle, expected) in [(true, "(#1=\"ab\" #1#)"), (false, "(\"ab\" \"ab\")")] {
        let options = PrintOptions::new().with_circle(circle);
        assert_eq!(
            render(&runtime, &mut ctx, &twice, &options).unwrap(),
            expected
        );
    }
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*, *PRINT-LENGTH*: a hidden element is not shared.
fn hidden_array_elements_do_not_give_a_label() {
    let (runtime, mut ctx) = context();
    for (dimensions, fill_pointer, length, expected) in [
        (vec![2], None, Some(1), "#((1) ...)"),
        (vec![2], None, None, "#(#1=(1) #1#)"),
        (vec![2], Some(1), None, "#((1))"),
        (vec![2, 2], None, Some(1), "#2A(((1) ...) ...)"),
        (vec![2, 1], None, Some(2), "#2A((#1=(1)) (#1#))"),
    ] {
        let array = array_of_one_list(&runtime, &mut ctx, &dimensions, fill_pointer);
        let options = PrintOptions::new().with_circle(true).with_length(length);
        assert_eq!(
            render(&runtime, &mut ctx, &array, &options).unwrap(),
            expected
        );
    }
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, package: &str, name: &str) -> HeapRootedWord {
    let package = runtime.find_package(ctx, package).unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap();
    HeapRootedWord::new(ctx, symbol).unwrap()
}

/// `((0 . tail) tail)`.
fn tail_and_element(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    tail: &HeapRootedWord,
) -> HeapRootedWord {
    let pair = make_cons(ctx, runtime, Word::fixnum(0), tail.get()).unwrap();
    let pair = HeapRootedWord::new(ctx, pair).unwrap();
    list(runtime, ctx, &[&pair, tail])
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*, *PRINT-LENGTH*: a labelled tail prints as a new list.
fn a_length_limit_does_not_lose_the_label_of_a_printed_list() {
    let (runtime, mut ctx) = context();
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let cycle = list(&runtime, &mut ctx, &[&one]);
    rplaca(&mut ctx, cycle.get(), cycle.get()).unwrap();

    let tail = list(&runtime, &mut ctx, &[&one, &cycle]);
    let cycle_in_tail = tail_and_element(&runtime, &mut ctx, &tail);

    let quote = symbol(&runtime, &mut ctx, "COMMON-LISP", "QUOTE");
    let quoted_cycle = list(&runtime, &mut ctx, &[&quote, &cycle]);

    let name = symbol(&runtime, &mut ctx, "COMMON-LISP-USER", "A");
    let part = list(&runtime, &mut ctx, &[&name]);
    let tail = list(&runtime, &mut ctx, &[&one, &part, &part]);
    let shared_in_tail = tail_and_element(&runtime, &mut ctx, &tail);

    for (object, length, expected) in [
        (&cycle_in_tail, 2, "((0 . #1=(1 #2=(#2#))) #1#)"),
        (&quoted_cycle, 1, "'#1=(#1#)"),
        (&shared_in_tail, 3, "((0 . #1=(1 #2=(A) #2#)) #1#)"),
    ] {
        let options = PrintOptions::new()
            .with_circle(true)
            .with_length(Some(length));
        assert_eq!(
            render(&runtime, &mut ctx, object, &options).unwrap(),
            expected
        );
    }
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*, *PRINT-LENGTH*: an element that *PRINT-LENGTH* hides is not shared.
fn hidden_list_elements_do_not_give_a_label() {
    let (runtime, mut ctx) = context();
    let [one, two, nine] =
        [1, 2, 9].map(|value| HeapRootedWord::new(&ctx, Word::fixnum(value)).unwrap());
    let cycle = list(&runtime, &mut ctx, &[&two]);
    rplacd(&mut ctx, cycle.get(), cycle.get()).unwrap();
    let cyclic_tail = make_cons(&mut ctx, &runtime, one.get(), cycle.get()).unwrap();
    let cyclic_tail = HeapRootedWord::new(&ctx, cyclic_tail).unwrap();

    let part = list(&runtime, &mut ctx, &[&one, &two]);
    let pair = make_cons(&mut ctx, &runtime, Word::fixnum(0), part.get()).unwrap();
    let pair = HeapRootedWord::new(&ctx, pair).unwrap();
    let shared_tail = list(&runtime, &mut ctx, &[&pair, &nine, &part]);

    let quote = symbol(&runtime, &mut ctx, "COMMON-LISP", "QUOTE");
    let quoted = list(&runtime, &mut ctx, &[&quote, &one]);
    let quoted_cell = cdr(&ctx, quoted.get()).unwrap();
    rplaca(&mut ctx, quoted_cell, quoted.get()).unwrap();

    let late = list(&runtime, &mut ctx, &[&one]);
    let number = list(&runtime, &mut ctx, &[&two]);
    let long = make_cons(&mut ctx, &runtime, Word::fixnum(0), late.get()).unwrap();
    let long = make_cons(&mut ctx, &runtime, Word::fixnum(0), long).unwrap();
    let long = HeapRootedWord::new(&ctx, long).unwrap();
    let first = list(&runtime, &mut ctx, &[&long, &number]);
    let second = list(&runtime, &mut ctx, &[&number, &late]);
    let second = list(&runtime, &mut ctx, &[&second, &late]);
    let label_after_limit = list(&runtime, &mut ctx, &[&first, &second]);

    for (object, length, expected) in [
        (
            &label_after_limit,
            2,
            "(((0 0 . #1=(1)) #2=(2)) ((#2# #1#) #1#))",
        ),
        (&cyclic_tail, 1, "(1 ...)"),
        (&cyclic_tail, 2, "(1 2 ...)"),
        (&cyclic_tail, 3, "(1 . #1=(2 . #1#))"),
        (&shared_tail, 2, "((0 1 ...) 9 ...)"),
        (&shared_tail, 3, "((0 . #1=(1 2)) 9 #1#)"),
        (&quoted, 0, "#1='#1#"),
    ] {
        let options = PrintOptions::new()
            .with_circle(true)
            .with_length(Some(length));
        assert_eq!(
            render(&runtime, &mut ctx, object, &options).unwrap(),
            expected
        );
    }
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: the list after QUOTE can be a shared object.
fn a_quote_form_with_a_labelled_tail_prints_as_a_list() {
    let (runtime, mut ctx) = context();
    let quote = symbol(&runtime, &mut ctx, "COMMON-LISP", "QUOTE");
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).unwrap();
    let form = list(&runtime, &mut ctx, &[&quote, &one]);
    let tail = cdr(&ctx, form.get()).unwrap();
    let tail = HeapRootedWord::new(&ctx, tail).unwrap();
    let shared = list(&runtime, &mut ctx, &[&tail, &form]);

    let cycle = list(&runtime, &mut ctx, &[&quote, &one]);
    let cycle_tail = cdr(&ctx, cycle.get()).unwrap();
    let cycle_tail = HeapRootedWord::new(&ctx, cycle_tail).unwrap();
    rplaca(&mut ctx, cycle_tail.get(), cycle.get()).unwrap();
    let pair = make_cons(&mut ctx, &runtime, cycle_tail.get(), cycle.get()).unwrap();
    let pair = HeapRootedWord::new(&ctx, pair).unwrap();

    let outer = make_cons(&mut ctx, &runtime, quote.get(), cycle_tail.get()).unwrap();
    let outer = HeapRootedWord::new(&ctx, outer).unwrap();

    for (object, length, expected) in [
        (&outer, Some(0), "'#1='#1#"),
        (&outer, Some(1), "(QUOTE . #1=((QUOTE . #1#)))"),
        (&pair, Some(1), "(#1=((QUOTE . #1#)) ...)"),
        (&cycle_tail, None, "#1=((QUOTE . #1#))"),
        (&cycle, None, "#1='#1#"),
        (&shared, None, "(#1=(1) (QUOTE . #1#))"),
        (&form, None, "'1"),
    ] {
        let options = PrintOptions::new().with_circle(true).with_length(length);
        assert_eq!(
            render(&runtime, &mut ctx, object, &options).unwrap(),
            expected
        );
    }
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: a structure can take part in a cycle.
fn a_structure_that_refers_to_itself_has_a_label() {
    let (runtime, mut ctx) = context();
    let node = symbol(&runtime, &mut ctx, "COMMON-LISP-USER", "NODE");
    let next = symbol(&runtime, &mut ctx, "COMMON-LISP-USER", "NEXT");
    let descriptor = make_simple_vector(&mut ctx, &runtime, &[next.get()]).unwrap();
    let slots = make_simple_vector(&mut ctx, &runtime, &[descriptor]).unwrap();
    let class = [node.get(), Word::NIL, Word::NIL, Word::NIL, slots];
    let class = make_simple_vector(&mut ctx, &runtime, &class).unwrap();
    let layout = runtime.register_structure_layout(1).unwrap();
    runtime
        .register_structure_class_with_parent(&mut ctx, layout, None, node.get(), class)
        .unwrap();
    let object = make_structure(&mut ctx, &runtime, layout, &[Word::NIL]).unwrap();
    let object = HeapRootedWord::new(&ctx, object).unwrap();
    structure_set(&mut ctx, object.get(), 0, object.get()).unwrap();

    let options = PrintOptions::new();
    assert_eq!(
        render(&runtime, &mut ctx, &object, &options.with_circle(true)).unwrap(),
        "#1=#S(NODE :NEXT #1#)"
    );
    assert!(matches!(
        render(&runtime, &mut ctx, &object, &options),
        Err(PrintError::Circularity)
    ));
}

#[test]
fn a_hash_table_prints_opaquely() {
    let (runtime, mut ctx) = context();
    runtime.register_layouts().unwrap();
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Eq, Weakness::None).unwrap();
    let object = HeapRootedWord::new(&ctx, table.as_word()).unwrap();
    let text = render(&runtime, &mut ctx, &object, &PrintOptions::new()).unwrap();
    assert!(text.starts_with("#<HASH-TABLE "), "{text}");
    assert!(text.ends_with('>'), "{text}");
}
