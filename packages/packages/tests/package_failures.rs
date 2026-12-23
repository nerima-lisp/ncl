//! Every package operation reports a failed read instead of continuing.

use ncl_object::package::{EXTERNAL, INTERNAL, LOCAL_NICKNAMES, NICKNAMES, SHADOWING, USED_BY};
use ncl_object::{
    ObjectError, Package, Runtime, StringObject, ThreadContext, Word, make_cons, make_string, put,
};
use ncl_packages::{PackageListOperations, PackageOperations};

/// A value no package slot may hold.
const BROKEN: Word = Word::fixnum(1);

struct Fixture {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Fixture {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        Ok(Self { runtime, ctx })
    }

    fn package(&mut self, name: &str) -> Result<Package, ObjectError> {
        Package::new(&mut self.ctx, &self.runtime, name)
    }

    fn string(&mut self, text: &str) -> Result<Word, ObjectError> {
        make_string(
            &mut self.ctx,
            &self.runtime,
            &text.chars().collect::<Vec<_>>(),
        )
    }

    fn intern(&mut self, package: Package) -> Result<(), ObjectError> {
        package.intern(&mut self.ctx, &self.runtime, "X")?;
        Ok(())
    }

    fn export(&mut self, package: Package) -> Result<bool, ObjectError> {
        let name = self.string("X")?;
        package.export(&mut self.ctx, &self.runtime, name)
    }

    fn corrupt(&mut self, package: Package, slot: usize) -> Result<(), ObjectError> {
        put(&mut self.ctx, package.as_word(), slot, BROKEN)
    }

    /// A package that owns `X`, used by a package that has its own `X`.
    fn used_package(&mut self) -> Result<(Package, Package), ObjectError> {
        let owner = self.package("OWNER")?;
        let user = self.package("USER")?;
        self.intern(owner)?;
        self.intern(user)?;
        user.use_package(&mut self.ctx, &self.runtime, owner.as_word())?;
        Ok((owner, user))
    }
}

#[test]
fn a_word_that_is_not_a_package_is_rejected() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let wanted = StringObject::from_word(fixture.string("N")?);
    let package = Package::from_word(BROKEN);
    assert!(package.for_each_symbol(&fixture.ctx, |_| {}).is_err());
    assert!(
        package
            .resolve_local_nickname(&fixture.ctx, wanted)
            .is_err()
    );
    Ok(())
}

#[test]
fn malformed_local_nickname_entries_are_rejected() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let package = fixture.package("HOME")?;
    let entry = make_cons(&mut fixture.ctx, &fixture.runtime, BROKEN, Word::NIL)?;
    let bad_name = make_cons(&mut fixture.ctx, &fixture.runtime, entry, Word::NIL)?;
    let bad_entry = make_cons(&mut fixture.ctx, &fixture.runtime, BROKEN, Word::NIL)?;
    for entries in [BROKEN, bad_entry, bad_name] {
        let wanted = fixture.string("N")?;
        let wanted = StringObject::from_word(wanted);
        put(
            &mut fixture.ctx,
            package.as_word(),
            LOCAL_NICKNAMES,
            entries,
        )?;
        assert!(
            package
                .resolve_local_nickname(&fixture.ctx, wanted)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn a_malformed_nickname_list_is_rejected() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let package = fixture.package("HOME")?;
    let nickname = fixture.string("N")?;
    fixture.corrupt(package, NICKNAMES)?;
    assert_eq!(
        package.add_nickname(&mut fixture.ctx, &fixture.runtime, nickname),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn malformed_symbol_tables_stop_export_unexport_and_import() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;

    let package = fixture.package("NO-INTERNAL")?;
    fixture.corrupt(package, INTERNAL)?;
    assert!(fixture.export(package).is_err());
    let name = fixture.string("X")?;
    assert!(
        package
            .import(&mut fixture.ctx, &fixture.runtime, name, Word::TRUE)
            .is_err()
    );

    let package = fixture.package("NO-EXTERNAL")?;
    fixture.intern(package)?;
    fixture.corrupt(package, EXTERNAL)?;
    assert!(fixture.export(package).is_err());
    let name = fixture.string("X")?;
    assert!(
        package
            .unexport(&mut fixture.ctx, &fixture.runtime, name)
            .is_err()
    );

    let package = fixture.package("EXPORTED")?;
    fixture.intern(package)?;
    assert_eq!(fixture.export(package), Ok(true));
    fixture.corrupt(package, INTERNAL)?;
    let name = fixture.string("X")?;
    assert!(
        package
            .unexport(&mut fixture.ctx, &fixture.runtime, name)
            .is_err()
    );
    Ok(())
}

#[test]
fn export_stops_on_a_malformed_user_of_the_package() -> Result<(), ObjectError> {
    for slot in [USED_BY, INTERNAL, SHADOWING] {
        let mut fixture = Fixture::new()?;
        let (owner, user) = fixture.used_package()?;
        if slot == USED_BY {
            fixture.corrupt(owner, slot)?;
        } else {
            fixture.corrupt(user, slot)?;
        }
        assert!(fixture.export(owner).is_err(), "slot {slot}");
    }
    Ok(())
}
