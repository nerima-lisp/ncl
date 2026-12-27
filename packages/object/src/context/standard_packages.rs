use super::ThreadContext;
use crate::object_access::{get, put};
use crate::{ObjectError, Runtime, make_cons, widetag};
use ncl_sys::Word;

impl ThreadContext {
    /// Recreate standard packages removed before a registration function runs.
    ///
    /// Registration functions call this to restore deleted standard packages.
    ///
    /// # Errors
    /// Returns an object-layer error if package creation or initialization fails.
    pub fn ensure_standard_packages(&mut self, runtime: &Runtime) -> Result<(), ObjectError> {
        // "NCL-NLX" homes the compiler-generated tokens `return-from`/`go`
        // desugar to when they escape into a closure (see
        // `ncl_compiler_front`'s `Context::token`, which interns
        // `NCL-NLX:BLOCK:<name>`/`NCL-NLX:TAG:<name>` symbols compiled code
        // then resolves as ordinary `catch` tags); it must exist before any
        // such form compiles.
        for name in [
            "COMMON-LISP",
            "COMMON-LISP-USER",
            "KEYWORD",
            "NCL",
            "NCL-NLX",
            "SB-EXT",
            "SB-THREAD",
            "SB-ALIEN",
            "SB-SYS",
            "SB-MOP",
            "SB-GRAY",
            "SB-UNICODE",
            "SB-DEBUG",
            "SB-ALIEN-INTERNALS",
            "SB-C",
            "SB-IMPL",
            "SB-INT",
            "SB-KERNEL",
            "SB-PCL",
            "SB-UNIX",
            "SB-VM",
        ] {
            runtime.ensure_package(self, name)?;
        }
        let mut common_lisp = runtime
            .find_package(self, "COMMON-LISP")
            .ok_or(ObjectError::Layout)?;
        let mut common_lisp_user = runtime
            .find_package(self, "COMMON-LISP-USER")
            .ok_or(ObjectError::Layout)?;
        crate::with_root(self, &mut common_lisp, |ctx, common_lisp| {
            crate::with_root(ctx, &mut common_lisp_user, |ctx, common_lisp_user| {
                let common_lisp_package = crate::Package::from_word(*common_lisp);
                let common_lisp_user_package = crate::Package::from_word(*common_lisp_user);
                common_lisp_user_package.ensure_unlocked(ctx)?;
                common_lisp_package.ensure_unlocked(ctx)?;

                let mut used = get(
                    ctx,
                    *common_lisp_user,
                    widetag::PACKAGE,
                    crate::package::USE_LIST,
                )?;
                while used != Word::NIL {
                    if ncl_sys::read_cons_word(&ctx.thread, used, 0) == Some(*common_lisp) {
                        return Ok(());
                    }
                    used =
                        ncl_sys::read_cons_word(&ctx.thread, used, 1).ok_or(ObjectError::Layout)?;
                }

                let use_list = get(
                    ctx,
                    *common_lisp_user,
                    widetag::PACKAGE,
                    crate::package::USE_LIST,
                )?;
                let used = make_cons(ctx, runtime, *common_lisp, use_list)?;
                put(ctx, *common_lisp_user, crate::package::USE_LIST, used)?;

                let mut used_by =
                    get(ctx, *common_lisp, widetag::PACKAGE, crate::package::USED_BY)?;
                while used_by != Word::NIL {
                    if ncl_sys::read_cons_word(&ctx.thread, used_by, 0) == Some(*common_lisp_user) {
                        return Ok(());
                    }
                    used_by = ncl_sys::read_cons_word(&ctx.thread, used_by, 1)
                        .ok_or(ObjectError::Layout)?;
                }

                let used_by_list =
                    get(ctx, *common_lisp, widetag::PACKAGE, crate::package::USED_BY)?;
                let used_by = make_cons(ctx, runtime, *common_lisp_user, used_by_list)?;
                put(ctx, *common_lisp, crate::package::USED_BY, used_by)?;
                Ok(())
            })
        })
    }
}
