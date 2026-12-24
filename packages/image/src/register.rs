//! Registration of the symbols owned by `ncl-image`.

use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, make_cons, make_string, set_symbol_special,
    set_symbol_value, with_rooted_slice,
};

/// Kind of binding a row requires for the ownership gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    /// A special variable: the symbol's special bit must be set.
    Variable,
    /// A function name: the runtime must have a registered function.
    Function,
    /// A class and a function name.
    ClassAndFunction,
}

/// One owned symbol.
#[derive(Clone, Copy, Debug)]
struct Row {
    package: &'static str,
    name: &'static str,
    kind: Kind,
}

/// The public `NCL-IMAGE` ownership surface.
const ROWS: &[Row] = &[
    Row {
        package: "NCL-IMAGE",
        name: "*POSIX-ARGV*",
        kind: Kind::Variable,
    },
    Row {
        package: "NCL-IMAGE",
        name: "EXIT",
        kind: Kind::ClassAndFunction,
    },
    Row {
        package: "NCL-IMAGE",
        name: "QUIT",
        kind: Kind::Function,
    },
    Row {
        package: "NCL-IMAGE",
        name: "SAVE-LISP-AND-DIE",
        kind: Kind::Function,
    },
    Row {
        package: "NCL-IMAGE",
        name: "OS-COLD-INIT-OR-REINIT",
        kind: Kind::Function,
    },
    Row {
        package: "NCL-IMAGE",
        name: "OS-DEINIT",
        kind: Kind::Function,
    },
    Row {
        package: "NCL-IMAGE",
        name: "OS-EXIT",
        kind: Kind::Function,
    },
];

/// Register every symbol owned by `ncl-image`.
///
/// This is the per-crate registration entry point that `ncl-stdlib` calls in
/// dependency order. It creates an internal context, so callers pass only the
/// shared runtime.
///
/// # Errors
///
/// Returns an object-layer error when package creation, interning, or
/// registration fails.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    for row in ROWS {
        let (symbol, _status) = runtime
            .ensure_package(&mut ctx, row.package)
            .and_then(|package| Package::from_word(package).intern(&mut ctx, runtime, row.name))?;
        match row.kind {
            // `*POSIX-ARGV*` is the only variable this crate owns.
            Kind::Variable => bind_command_line(runtime, &mut ctx, symbol)?,
            Kind::Function => {
                runtime.define_function(&mut ctx, row.package, row.name, Word::UNBOUND)?;
            }
            Kind::ClassAndFunction => {
                runtime.define_function(&mut ctx, row.package, row.name, Word::UNBOUND)?;
                runtime.define_class(&mut ctx, row.name, Word::fixnum(1))?;
            }
        }
    }
    Ok(())
}

/// Make `symbol` special and set it to the process command line, the program name
/// first. Bytes that
/// are not UTF-8 read as U+FFFD.
fn bind_command_line(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    symbol: Word,
) -> Result<(), ObjectError> {
    set_symbol_special(ctx, symbol, true).and_then(|()| {
        with_rooted_slice(ctx, &[symbol, Word::NIL, Word::NIL], |ctx, roots| {
            let [symbol, list, argument] = roots else {
                return Err(ObjectError::Layout);
            };
            for text in std::env::args_os().collect::<Vec<_>>().iter().rev() {
                let text = text.to_string_lossy().chars().collect::<Vec<_>>();
                *argument = make_string(ctx, runtime, &text)?;
                *list = make_cons(ctx, runtime, *argument, *list)?;
            }
            set_symbol_value(ctx, *symbol, *list)
        })
    })
}

#[cfg(test)]
mod tests {
    use ncl_object::StorageCondition;

    use super::*;

    const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
    /// Bounds the sweep: two allocations for each argument of the test process.
    const ALLOCATION_LIMIT: usize = 1024;

    #[test]
    fn binding_the_command_line_reports_each_failed_allocation() -> Result<(), ObjectError> {
        for count in 0..ALLOCATION_LIMIT {
            let runtime = Runtime::new()?;
            let mut ctx = ThreadContext::new();
            ctx.register(&runtime)?;
            let package = runtime.ensure_package(&mut ctx, "NCL-IMAGE")?;
            let (symbol, _status) =
                Package::from_word(package).intern(&mut ctx, &runtime, "*POSIX-ARGV*")?;
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = bind_command_line(&runtime, &mut ctx, symbol);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Ok(()) => {
                    assert!(count > 0, "binding the command line allocates nothing");
                    return Ok(());
                }
                Err(error) => assert_eq!(error, EXHAUSTED, "at allocation {count}"),
            }
        }
        Err(EXHAUSTED)
    }
}
