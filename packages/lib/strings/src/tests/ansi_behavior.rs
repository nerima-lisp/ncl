use super::{call, call_result, keyword, string_value};
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, LispError, MultipleValues, ObjectError, ObjectType,
    Parameter, ParameterType, ProgramError, Runtime, RustBuiltin, ThreadContext, Word,
};

thread_local! {
    static SIGNALLED: std::cell::Cell<Option<LispError>> = const { std::cell::Cell::new(None) };
}

/// Stand in for the condition layer and keep the typed error the builtin raised.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature is fixed by LispErrorConverter"
)]
fn record(_: &mut ThreadContext, _: &Runtime, error: LispError) -> Result<Word, ObjectError> {
    SIGNALLED.set(Some(error));
    Ok(Word::NIL)
}

fn fresh() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    crate::register(&runtime, &mut ctx).unwrap_or_else(|error| panic!("register: {error:?}"));
    runtime.register_lisp_error_converter(record);
    (runtime, ctx)
}

fn chars(values: &[char]) -> Vec<Word> {
    values
        .iter()
        .map(|&value| Word::character(u32::from(value)))
        .collect()
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, value: &str) -> Word {
    ncl_object::make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
        .unwrap_or_else(|error| panic!("string: {error:?}"))
}

fn failure(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> LispError {
    assert_eq!(
        call_result(runtime, ctx, name, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    SIGNALLED
        .take()
        .unwrap_or_else(|| panic!("{name} signalled no Lisp error"))
}

#[test]
fn character_comparisons_accept_one_argument_and_check_every_pair() {
    let (runtime, mut ctx) = fresh();
    for name in [
        "CHAR=",
        "CHAR/=",
        "CHAR<",
        "CHAR>",
        "CHAR<=",
        "CHAR>=",
        "CHAR-EQUAL",
        "CHAR-NOT-EQUAL",
        "CHAR-LESSP",
        "CHAR-GREATERP",
        "CHAR-NOT-GREATERP",
        "CHAR-NOT-LESSP",
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &chars(&['a'])),
            Word::TRUE,
            "{name}"
        );
    }
    for (name, args, expected) in [
        ("CHAR/=", ['a', 'b', 'a'], Word::NIL),
        ("CHAR/=", ['a', 'b', 'c'], Word::TRUE),
        ("CHAR-NOT-EQUAL", ['a', 'b', 'A'], Word::NIL),
    ] {
        assert_eq!(call(&runtime, &mut ctx, name, &chars(&args)), expected);
    }
    let mut args = chars(&['b', 'a']);
    args.push(Word::fixnum(1));
    assert_eq!(
        failure(&runtime, &mut ctx, "CHAR<", &args),
        LispError::TypeError {
            datum: Word::fixnum(1),
            expected: ObjectType::Character
        }
    );
}

#[test]
fn case_is_a_round_trip_pair() {
    let (runtime, mut ctx) = fresh();
    let sharp_s = Word::character(u32::from('ß'));
    assert_eq!(call(&runtime, &mut ctx, "CHAR-UPCASE", &[sharp_s]), sharp_s);
    assert_eq!(
        call(&runtime, &mut ctx, "BOTH-CASE-P", &[sharp_s]),
        Word::NIL
    );
    let input = string(&runtime, &mut ctx, "aß1b");
    let upper = call(&runtime, &mut ctx, "STRING-UPCASE", &[input]);
    assert_eq!(string_value(&ctx, upper), "Aß1B");
    assert_eq!(
        call(&runtime, &mut ctx, "ALPHANUMERICP", &chars(&['²'])),
        Word::NIL
    );
}

#[test]
fn code_char_returns_nil_for_surrogates_and_rejects_other_objects() {
    let (runtime, mut ctx) = fresh();
    assert_eq!(
        call(&runtime, &mut ctx, "CODE-CHAR", &[Word::fixnum(0xD800)]),
        Word::NIL
    );
    assert_eq!(
        failure(&runtime, &mut ctx, "CODE-CHAR", &[Word::fixnum(-1)]),
        LispError::TypeError {
            datum: Word::fixnum(-1),
            expected: ObjectType::Fixnum
        }
    );
}

#[test]
fn bounding_keywords_accept_nil_end_and_keep_the_leftmost_value() {
    let (runtime, mut ctx) = fresh();
    let input = string(&runtime, &mut ctx, "abc");
    let start = keyword(&mut ctx, &runtime, "START");
    let end = keyword(&mut ctx, &runtime, "END");
    let allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS");
    let other = keyword(&mut ctx, &runtime, "OTHER");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, end, Word::NIL],
    );
    assert_eq!(string_value(&ctx, upper), "ABC");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, start, Word::fixnum(1), start, Word::fixnum(2)],
    );
    assert_eq!(string_value(&ctx, upper), "aBC");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, allow, Word::TRUE],
    );
    assert_eq!(string_value(&ctx, upper), "ABC");
    assert_eq!(
        failure(
            &runtime,
            &mut ctx,
            "STRING-UPCASE",
            &[input, other, Word::TRUE]
        ),
        LispError::ProgramError(ProgramError::UnknownKeyword)
    );
    assert_eq!(
        failure(&runtime, &mut ctx, "STRING-UPCASE", &[input, start]),
        LispError::ProgramError(ProgramError::OddKeywordArguments)
    );
    // The mismatch index of an equal prefix is the end of the first string.
    let same = string(&runtime, &mut ctx, "abc");
    assert_eq!(
        call(&runtime, &mut ctx, "STRING<=", &[input, same]),
        Word::fixnum(3)
    );
}

#[test]
fn trim_accepts_any_character_sequence_and_make_string_takes_an_element_type() {
    let (runtime, mut ctx) = fresh();
    let input = string(&runtime, &mut ctx, "xxaxx");
    let mut bag = ncl_object::make_cons(
        &mut ctx,
        &runtime,
        Word::character(u32::from('x')),
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("cons: {error:?}"));
    let _root = ncl_object::push_root(&mut ctx, &mut bag);
    let trimmed = call(&runtime, &mut ctx, "STRING-TRIM", &[bag, input]);
    assert_eq!(string_value(&ctx, trimmed), "a");
    let element_type = keyword(&mut ctx, &runtime, "ELEMENT-TYPE");
    let made = call(
        &runtime,
        &mut ctx,
        "MAKE-STRING",
        &[Word::fixnum(2), element_type, Word::NIL],
    );
    assert_eq!(string_value(&ctx, made), "  ");
}

#[test]
fn every_character_builtin_answers_for_a_cased_character() {
    let (runtime, mut ctx) = fresh();
    for (name, value, expected) in [
        ("CHARACTERP", 'a', Word::TRUE),
        ("ALPHA-CHAR-P", 'a', Word::TRUE),
        ("ALPHA-CHAR-P", '1', Word::NIL),
        ("UPPER-CASE-P", 'A', Word::TRUE),
        ("UPPER-CASE-P", 'a', Word::NIL),
        ("LOWER-CASE-P", 'a', Word::TRUE),
        ("LOWER-CASE-P", 'A', Word::NIL),
        ("CHAR-DOWNCASE", 'A', Word::character(u32::from('a'))),
        ("CHAR-CODE", 'a', Word::fixnum(97)),
        ("CHAR-INT", 'a', Word::fixnum(97)),
        ("DIGIT-CHAR-P", '7', Word::fixnum(7)),
        ("DIGIT-CHAR-P", 'a', Word::NIL),
        ("DIGIT-CHAR-P", '?', Word::NIL),
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &chars(&[value])),
            expected,
            "{name} {value}"
        );
    }
    for value in ['a', 'A'] {
        let args = [Word::character(u32::from(value)), Word::fixnum(16)];
        assert_eq!(
            call(&runtime, &mut ctx, "DIGIT-CHAR-P", &args),
            Word::fixnum(10)
        );
    }
    assert_eq!(
        call(&runtime, &mut ctx, "CHARACTERP", &[Word::fixnum(1)]),
        Word::NIL
    );
}

#[test]
fn every_character_comparison_orders_its_arguments() {
    let (runtime, mut ctx) = fresh();
    // Each row: the answers for (a b), (b a) and (a A).
    for (name, expected) in [
        ("CHAR=", [false, false, false]),
        ("CHAR/=", [true, true, true]),
        ("CHAR<", [true, false, false]),
        ("CHAR>", [false, true, true]),
        ("CHAR<=", [true, false, false]),
        ("CHAR>=", [false, true, true]),
        ("CHAR-EQUAL", [false, false, true]),
        ("CHAR-NOT-EQUAL", [true, true, false]),
        ("CHAR-LESSP", [true, false, false]),
        ("CHAR-GREATERP", [false, true, false]),
        ("CHAR-NOT-GREATERP", [true, false, true]),
        ("CHAR-NOT-LESSP", [false, true, true]),
    ] {
        for (args, expected) in [['a', 'b'], ['b', 'a'], ['a', 'A']]
            .into_iter()
            .zip(expected)
        {
            assert_eq!(
                call(&runtime, &mut ctx, name, &chars(&args)) != Word::NIL,
                expected,
                "{name} {args:?}"
            );
        }
    }
}

#[test]
fn every_string_comparison_returns_the_mismatch_index() {
    let (runtime, mut ctx) = fresh();
    let mut low = string(&runtime, &mut ctx, "xa");
    let _low = ncl_object::push_root(&mut ctx, &mut low);
    let mut high = string(&runtime, &mut ctx, "xB");
    let _high = ncl_object::push_root(&mut ctx, &mut high);
    let index = Some(1);
    // Each row: the answers for ("xa" "xB") and ("xB" "xa").
    for (name, expected) in [
        ("STRING=", [None, None]),
        ("STRING/=", [index, index]),
        ("STRING<", [None, index]),
        ("STRING>", [index, None]),
        ("STRING<=", [None, index]),
        ("STRING>=", [index, None]),
        ("STRING-EQUAL", [None, None]),
        ("STRING-NOT-EQUAL", [index, index]),
        ("STRING-LESSP", [index, None]),
        ("STRING-GREATERP", [None, index]),
        ("STRING-NOT-GREATERP", [index, None]),
        ("STRING-NOT-LESSP", [None, index]),
    ] {
        for (args, expected) in [[low, high], [high, low]].into_iter().zip(expected) {
            assert_eq!(
                call(&runtime, &mut ctx, name, &args),
                expected.map_or(Word::NIL, Word::fixnum),
                "{name}"
            );
        }
    }
    assert_eq!(call(&runtime, &mut ctx, "STRING=", &[low, low]), Word::TRUE);
}

#[test]
fn string_case_and_trim_builtins_accept_designators() {
    let (runtime, mut ctx) = fresh();
    let mut symbol = keyword(&mut ctx, &runtime, "AB");
    let _symbol = ncl_object::push_root(&mut ctx, &mut symbol);
    let letter = Word::character(u32::from('q'));
    for (name, input, expected) in [
        ("STRING", symbol, "AB"),
        ("STRING", letter, "q"),
        ("STRING-DOWNCASE", symbol, "ab"),
        ("STRING-CAPITALIZE", symbol, "Ab"),
        ("STRING-UPCASE", letter, "Q"),
    ] {
        let result = call(&runtime, &mut ctx, name, &[input]);
        assert_eq!(string_value(&ctx, result), expected, "{name}");
    }
    let mut bag = ncl_object::make_simple_vector(&mut ctx, &runtime, &chars(&['x']))
        .unwrap_or_else(|error| panic!("vector: {error:?}"));
    let _bag = ncl_object::push_root(&mut ctx, &mut bag);
    let mut input = string(&runtime, &mut ctx, "xax");
    let _input = ncl_object::push_root(&mut ctx, &mut input);
    for (name, expected) in [
        ("STRING-TRIM", "a"),
        ("STRING-LEFT-TRIM", "ax"),
        ("STRING-RIGHT-TRIM", "xa"),
    ] {
        let result = call(&runtime, &mut ctx, name, &[bag, input]);
        assert_eq!(string_value(&ctx, result), expected, "{name}");
    }
    let untouched = call(&runtime, &mut ctx, "STRING-TRIM", &[Word::NIL, input]);
    assert_eq!(string_value(&ctx, untouched), "xax");
}

#[test]
fn designators_and_bounds_reject_other_objects_with_typed_errors() {
    let (runtime, mut ctx) = fresh();
    let mut input = string(&runtime, &mut ctx, "abc");
    let _input = ncl_object::push_root(&mut ctx, &mut input);
    let start = keyword(&mut ctx, &runtime, "START");
    let number = Word::fixnum(5);
    let not = |expected| LispError::TypeError {
        datum: number,
        expected,
    };
    for (name, args, expected) in [
        ("STRING", vec![number], not(ObjectType::String)),
        ("STRING-UPCASE", vec![number], not(ObjectType::String)),
        ("NSTRING-UPCASE", vec![number], not(ObjectType::String)),
        (
            "STRING-UPCASE",
            vec![input, start, number],
            not(ObjectType::Fixnum),
        ),
        (
            "STRING-UPCASE",
            vec![input, number, number],
            LispError::ProgramError(ProgramError::UnknownKeyword),
        ),
        (
            "NSTRING-UPCASE",
            vec![input, start],
            LispError::ProgramError(ProgramError::OddKeywordArguments),
        ),
        (
            "NSTRING-UPCASE",
            vec![input, number, number],
            LispError::ProgramError(ProgramError::UnknownKeyword),
        ),
        (
            "STRING-UPCASE",
            vec![input, start, input],
            LispError::TypeError {
                datum: input,
                expected: ObjectType::Fixnum,
            },
        ),
        ("CHAR-NAME", vec![number], not(ObjectType::Character)),
        ("NAME-CHAR", vec![number], not(ObjectType::String)),
        ("CHARACTER", vec![number], not(ObjectType::String)),
    ] {
        assert_eq!(failure(&runtime, &mut ctx, name, &args), expected, "{name}");
    }
    // `ObjectType` cannot name a sequence, so only the datum is part of the contract.
    assert!(matches!(
        failure(&runtime, &mut ctx, "STRING-TRIM", &[number, input]),
        LispError::TypeError { datum, .. } if datum == number
    ));
    let end = keyword(&mut ctx, &runtime, "END");
    assert_eq!(
        failure(
            &runtime,
            &mut ctx,
            "STRING-UPCASE",
            &[input, start, Word::fixnum(2), end, Word::fixnum(1)]
        ),
        LispError::TypeError {
            datum: Word::fixnum(2),
            expected: ObjectType::Fixnum
        }
    );
    assert_eq!(
        failure(&runtime, &mut ctx, "CHAR-INT", &[number]),
        not(ObjectType::Character)
    );
    let letter = Word::character(u32::from('a'));
    for radix in [Word::fixnum(99), letter] {
        assert_eq!(
            failure(&runtime, &mut ctx, "DIGIT-CHAR-P", &[letter, radix]),
            LispError::TypeError {
                datum: radix,
                expected: ObjectType::Fixnum
            }
        );
    }
    let mut dotted = ncl_object::make_cons(&mut ctx, &runtime, input, number)
        .unwrap_or_else(|error| panic!("cons: {error:?}"));
    let _dotted = ncl_object::push_root(&mut ctx, &mut dotted);
    assert_eq!(
        failure(&runtime, &mut ctx, "STRING-TRIM", &[dotted, input]),
        not(ObjectType::Cons)
    );
}

#[test]
fn registration_keeps_an_earlier_class_descriptor() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let descriptor = Word::fixnum(7);
    runtime
        .define_class(&mut ctx, "CHARACTER", descriptor)
        .unwrap_or_else(|error| panic!("class: {error:?}"));
    crate::register(&runtime, &mut ctx).unwrap_or_else(|error| panic!("register: {error:?}"));
    assert_eq!(runtime.class(&mut ctx, "CHARACTER"), Some(descriptor));
}

#[test]
fn general_category_names_the_unicode_class() {
    let (runtime, mut ctx) = fresh();
    let function = runtime
        .function(&mut ctx, "NCL-UNICODE", "GENERAL-CATEGORY")
        .and_then(|word| ncl_object::FunctionObject::try_from(word).ok())
        .unwrap_or_else(|| panic!("missing builtin GENERAL-CATEGORY"));
    let category = runtime
        .call_builtin(&mut ctx, function, &chars(&['a']))
        .unwrap_or_else(|error| panic!("GENERAL-CATEGORY: {error:?}"));
    assert_eq!(string_value(&ctx, category), "Ll");
}

#[test]
fn non_ascii_decimal_digits_are_alphanumeric_and_have_weights() {
    let (runtime, mut ctx) = fresh();
    for (value, weight) in [('\u{663}', 3), ('\u{ff13}', 3), ('\u{1d7d0}', 2)] {
        assert_eq!(
            call(&runtime, &mut ctx, "ALPHANUMERICP", &chars(&[value])),
            Word::TRUE,
            "{value}"
        );
        assert_eq!(
            call(&runtime, &mut ctx, "DIGIT-CHAR-P", &chars(&[value])),
            Word::fixnum(weight),
            "{value}"
        );
    }
    let binary = [Word::character(0x663), Word::fixnum(2)];
    assert_eq!(call(&runtime, &mut ctx, "DIGIT-CHAR-P", &binary), Word::NIL);
    assert_eq!(
        call(&runtime, &mut ctx, "DIGIT-CHAR-P", &chars(&['\u{b2}'])),
        Word::NIL
    );
    let input = string(&runtime, &mut ctx, "\u{663}A");
    let capitalized = call(&runtime, &mut ctx, "STRING-CAPITALIZE", &[input]);
    assert_eq!(string_value(&ctx, capitalized), "\u{663}a");
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .unwrap_or_else(|| panic!("missing COMMON-LISP"));
    ncl_object::Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap_or_else(|error| panic!("intern {name}: {error:?}"))
        .0
}

#[test]
fn make_string_accepts_only_character_element_types() {
    let (runtime, mut ctx) = fresh();
    let element_type = keyword(&mut ctx, &runtime, "ELEMENT-TYPE");
    for name in ["CHARACTER", "BASE-CHAR", "STANDARD-CHAR", "EXTENDED-CHAR"] {
        let specifier = symbol(&runtime, &mut ctx, name);
        let made = call(
            &runtime,
            &mut ctx,
            "MAKE-STRING",
            &[Word::fixnum(1), element_type, specifier],
        );
        assert_eq!(string_value(&ctx, made), " ", "{name}");
    }
    let rejected = [
        symbol(&runtime, &mut ctx, "INTEGER"),
        symbol(&runtime, &mut ctx, "STRING"),
        keyword(&mut ctx, &runtime, "CHARACTER"),
        Word::fixnum(1),
    ];
    for specifier in rejected {
        assert_eq!(
            failure(
                &runtime,
                &mut ctx,
                "MAKE-STRING",
                &[Word::fixnum(1), element_type, specifier]
            ),
            LispError::TypeError {
                datum: specifier,
                expected: ObjectType::Character
            }
        );
    }
}

macro_rules! expander {
    ($function:ident, $expansion:literal) => {
        fn $function(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            _: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            Ok(symbol(runtime, ctx, $expansion))
        }
    };
}

expander!(expand_to_character, "CHARACTER");
expander!(expand_to_standard_char, "STANDARD-CHAR");
expander!(expand_to_integer, "INTEGER");

/// Define `name` the way `deftype` does, with `function` as its expander.
fn define_type(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &'static str,
    function: RustBuiltin,
) -> Word {
    const FORM: &[Parameter] = &[Parameter {
        name: BuiltinName::new("FORM"),
        ty: ParameterType::Any,
    }];
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclUnicode, BuiltinName::new(name)),
            BuiltinImplementation::direct(
                Builtin {
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                    lambda_list: LambdaList::fixed(FORM),
                },
                function,
            ),
        )
        .unwrap_or_else(|error| panic!("expander {name}: {error:?}"));
    let expander = runtime
        .function(ctx, "NCL-UNICODE", name)
        .unwrap_or_else(|| panic!("missing expander {name}"));
    let package = runtime
        .ensure_package(ctx, "NCL")
        .unwrap_or_else(|error| panic!("package: {error:?}"));
    let property = ncl_object::Package::from_word(package)
        .intern(ctx, runtime, "DEFTYPE-EXPANDER")
        .unwrap_or_else(|error| panic!("property: {error:?}"))
        .0;
    let type_name = symbol(runtime, ctx, name);
    let plist = list(runtime, ctx, &[property, expander]);
    ncl_object::set_symbol_plist(ctx, type_name, plist)
        .unwrap_or_else(|error| panic!("plist: {error:?}"));
    type_name
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, items: &[Word]) -> Word {
    items.iter().rev().fold(Word::NIL, |tail, &item| {
        ncl_object::make_cons(ctx, runtime, item, tail)
            .unwrap_or_else(|error| panic!("cons: {error:?}"))
    })
}

fn make_typed_string(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    element_type: Word,
    initial: char,
) -> Result<Word, ObjectError> {
    let element_type_key = keyword(ctx, runtime, "ELEMENT-TYPE");
    let initial_key = keyword(ctx, runtime, "INITIAL-ELEMENT");
    call_result(
        runtime,
        ctx,
        "MAKE-STRING",
        &[
            Word::fixnum(1),
            element_type_key,
            element_type,
            initial_key,
            Word::character(u32::from(initial)),
        ],
    )
}

#[test]
fn make_string_rejects_only_element_types_it_can_refute() {
    let (runtime, mut ctx) = fresh();
    let [and, or, not, character, base_char, integer, unknown] = [
        "AND",
        "OR",
        "NOT",
        "CHARACTER",
        "BASE-CHAR",
        "INTEGER",
        "NO-SUCH-TYPE",
    ]
    .map(|name| symbol(&runtime, &mut ctx, name));
    let negation = list(&runtime, &mut ctx, &[not, base_char]);
    let accepted = [
        list(&runtime, &mut ctx, &[and, character, negation]),
        list(&runtime, &mut ctx, &[or, base_char, character]),
        list(&runtime, &mut ctx, &[or, character, unknown]),
        unknown,
        define_type(&runtime, &mut ctx, "MY-CHAR", expand_to_character),
    ];
    for specifier in accepted {
        let made = make_typed_string(&runtime, &mut ctx, specifier, 'a')
            .unwrap_or_else(|error| panic!("MAKE-STRING: {error:?}"));
        assert_eq!(string_value(&ctx, made), "a");
    }
    let rejected = [
        list(&runtime, &mut ctx, &[or, character, integer]),
        define_type(&runtime, &mut ctx, "MY-INTEGER", expand_to_integer),
    ];
    for specifier in rejected {
        assert_eq!(
            make_typed_string(&runtime, &mut ctx, specifier, 'a'),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            SIGNALLED.take(),
            Some(LispError::TypeError {
                datum: specifier,
                expected: ObjectType::Character
            })
        );
    }
}

#[test]
fn standard_char_strings_reject_other_initial_elements() {
    let (runtime, mut ctx) = fresh();
    let standard_char = symbol(&runtime, &mut ctx, "STANDARD-CHAR");
    let alias = define_type(
        &runtime,
        &mut ctx,
        "MY-STANDARD-CHAR",
        expand_to_standard_char,
    );
    for specifier in [standard_char, alias] {
        assert!(make_typed_string(&runtime, &mut ctx, specifier, 'a').is_ok());
        let lambda = Word::character(u32::from('λ'));
        assert_eq!(
            make_typed_string(&runtime, &mut ctx, specifier, 'λ'),
            Err(ObjectError::TypeError)
        );
        // `ObjectType` cannot name `standard-char`, so only the datum is part of the contract.
        assert!(matches!(
            SIGNALLED.take(),
            Some(LispError::TypeError { datum, .. }) if datum == lambda
        ));
    }
    let base_char = symbol(&runtime, &mut ctx, "BASE-CHAR");
    assert!(make_typed_string(&runtime, &mut ctx, base_char, 'λ').is_ok());
}

expander!(expand_to_itself, "MY-CYCLE");

#[test]
fn comparisons_and_make_string_signal_typed_errors_for_bad_arguments() {
    let (runtime, mut ctx) = fresh();
    let mut input = string(&runtime, &mut ctx, "abc");
    let _input = ncl_object::push_root(&mut ctx, &mut input);
    let number = Word::fixnum(5);
    let [start1, start2, initial, element_type] =
        ["START1", "START2", "INITIAL-ELEMENT", "ELEMENT-TYPE"]
            .map(|name| keyword(&mut ctx, &runtime, name));
    let cycle = define_type(&runtime, &mut ctx, "MY-CYCLE", expand_to_itself);
    let not = |datum, expected| LispError::TypeError { datum, expected };
    for (name, args, expected) in [
        (
            "STRING=",
            vec![number, input],
            not(number, ObjectType::String),
        ),
        (
            "STRING=",
            vec![input, number],
            not(number, ObjectType::String),
        ),
        (
            "STRING=",
            vec![input, input, start1],
            LispError::ProgramError(ProgramError::OddKeywordArguments),
        ),
        (
            "STRING=",
            vec![input, input, start1, number],
            not(number, ObjectType::Fixnum),
        ),
        (
            "STRING=",
            vec![input, input, start2, number],
            not(number, ObjectType::Fixnum),
        ),
        (
            "MAKE-STRING",
            vec![number, initial, number],
            not(number, ObjectType::Character),
        ),
        (
            "MAKE-STRING",
            vec![number, element_type, cycle],
            not(cycle, ObjectType::Character),
        ),
    ] {
        assert_eq!(failure(&runtime, &mut ctx, name, &args), expected, "{name}");
    }
}
