//! Package-operation failures reached through standard stream registration.

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, with_rooted_slice};

#[derive(Clone, Copy)]
enum Setup {
    MissingUpcase,
    MissingKeywordPackage,
}

fn call_package_builtin(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .unwrap_or_else(|| panic!("{name} builtin is not registered"));
    runtime.call_builtin(ctx, function, args)
}

fn register_with_released_pages(setup: Setup, released_pages: usize) -> Result<(), ObjectError> {
    const PAGE_WORDS: usize = 32 * 1024 / std::mem::size_of::<Word>();
    let default_runtime = Runtime::new()?;
    let mut config = default_runtime.gc_config();
    config.dynamic_space_size = 16 * 1024 * 1024;
    drop(default_runtime);
    let runtime = Runtime::with_config(config)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_stdlib::register_all(&mut ctx, &runtime)?;

    let keyword = runtime
        .find_package(&ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("KEYWORD package is not registered"));
    match setup {
        Setup::MissingUpcase => {
            let name = ncl_object::Package::from_word(keyword)
                .find_symbol_by_name(&mut ctx, "UPCASE")?
                .ok_or(ObjectError::Layout)?
                .0;
            assert_eq!(
                call_package_builtin(&runtime, &mut ctx, "UNINTERN", &[name, keyword])?,
                Word::TRUE
            );
        }
        Setup::MissingKeywordPackage => {
            assert_eq!(
                call_package_builtin(&runtime, &mut ctx, "DELETE-PACKAGE", &[keyword])?,
                Word::TRUE
            );
            assert!(runtime.find_package(&ctx, "KEYWORD").is_none());
        }
    }

    let roots = vec![Word::NIL; config.dynamic_space_size / (32 * 1024) + PAGE_WORDS];
    with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let mut next_root = 0;
        let mut page_roots = 0;
        for words in [PAGE_WORDS - 1, 1] {
            loop {
                match ncl_object::allocate(ctx, &runtime, 0x7f, words) {
                    Ok(value) => {
                        roots[next_root] = value;
                        next_root += 1;
                        if words == PAGE_WORDS - 1 {
                            page_roots += 1;
                        }
                    }
                    Err(ObjectError::Storage(ncl_sys::StorageCondition::CapacityExceeded)) => {
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        for root in &mut roots[page_roots - released_pages..page_roots] {
            *root = Word::NIL;
        }
        ctx.collect(true)?;
        ncl_lib_streams::register(&runtime, ctx)
    })
}

#[test]
fn upcase_interning_propagates_capacity_errors() {
    let mut saw_capacity_error = false;
    let mut succeeded = false;
    for released_pages in 0..=32 {
        match register_with_released_pages(Setup::MissingUpcase, released_pages) {
            Err(ObjectError::Storage(ncl_sys::StorageCondition::CapacityExceeded)) => {
                saw_capacity_error = true;
            }
            Ok(()) => {
                succeeded = true;
                break;
            }
            Err(error) => panic!("unexpected registration error: {error:?}"),
        }
    }
    assert!(saw_capacity_error);
    assert!(
        succeeded,
        "registration should succeed with sufficient capacity"
    );
}

#[test]
fn keyword_package_creation_propagates_capacity_errors() {
    let mut saw_capacity_error = false;
    let mut succeeded = false;
    for released_pages in 0..=32 {
        match register_with_released_pages(Setup::MissingKeywordPackage, released_pages) {
            Err(ObjectError::Storage(ncl_sys::StorageCondition::CapacityExceeded)) => {
                saw_capacity_error = true;
            }
            Ok(()) => {
                succeeded = true;
                break;
            }
            Err(error) => panic!("unexpected registration error: {error:?}"),
        }
    }
    assert!(saw_capacity_error);
    assert!(
        succeeded,
        "registration should succeed with sufficient capacity"
    );
}
