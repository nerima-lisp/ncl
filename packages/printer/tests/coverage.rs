#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! The ownership gate: `ncl-printer` must register every symbol it owns.

#[test]
fn registers_every_owned_symbol() {
    let runtime = ncl_object::Runtime::new().unwrap();
    let mut ctx = ncl_object::ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    let table = include_str!("../ownership.tsv");
    ncl_ownership::assert_crate_coverage_from_table(&runtime, &mut ctx, table, "ncl-printer")
        .unwrap();
}

#[test]
fn registers_ncl_ext_printer_extensions() {
    let runtime = ncl_object::Runtime::new().unwrap();
    let mut ctx = ncl_object::ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();

    for name in [
        "PRINT-SYMBOL-WITH-PREFIX",
        "PRINT-UNREADABLY",
        "OBJECT-IDENTITY",
    ] {
        assert!(
            runtime.function(&mut ctx, "NCL-EXT", name).is_some(),
            "{name}"
        );
    }
    let package = runtime.find_package(&ctx, "NCL-EXT").unwrap();
    for name in ["*PRINT-CIRCLE-NOT-SHARED*", "*PRINT-VECTOR-LENGTH*"] {
        let symbol = ncl_object::Package::from_word(package)
            .intern(&mut ctx, &runtime, name)
            .unwrap()
            .0;
        assert!(
            ncl_object::symbol_is_special(&ctx, symbol).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn the_extension_variables_reach_the_print_options() {
    let runtime = ncl_object::Runtime::new().unwrap();
    let mut ctx = ncl_object::ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    let options = ncl_printer::PrintOptions::from_specials(&mut ctx, &runtime);
    assert_eq!(
        options.circle_sharing_mode(),
        ncl_printer::CircleSharingMode::AllOccurrences
    );
    assert_eq!(options.vector_length(), None);

    for (name, value) in [
        ("*PRINT-CIRCLE-NOT-SHARED*", ncl_object::Word::TRUE),
        ("*PRINT-VECTOR-LENGTH*", ncl_object::Word::fixnum(3)),
    ] {
        let package = runtime.find_package(&ctx, "NCL-EXT").unwrap();
        let symbol = ncl_object::Package::from_word(package)
            .intern(&mut ctx, &runtime, name)
            .unwrap()
            .0;
        ncl_object::set_symbol_value(&mut ctx, symbol, value).unwrap();
    }
    let options = ncl_printer::PrintOptions::from_specials(&mut ctx, &runtime);
    assert_eq!(
        options.circle_sharing_mode(),
        ncl_printer::CircleSharingMode::OnlyShared
    );
    assert_eq!(
        options.vector_length(),
        Some(ncl_printer::NonNegative::new(3))
    );
}
