//! Every package operation reports a failed read instead of continuing.

use ncl_object::package::{
    EXTERNAL, INTERNAL, LOCAL_NICKNAMES, LOCK, NICKNAMES, SHADOWING, USED_BY,
};
use ncl_object::{
    FindStatus, HeapRootedWord, ObjectError, Package, Runtime, StorageCondition, StringObject,
    ThreadContext, Word, allocate, get, make_cons, make_string, put, widetag,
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

fn failed_symbol_move_preserves_status(export: bool) -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let package = fixture.package("MOVE")?;
    let package = HeapRootedWord::new(&fixture.ctx, package.as_word())?;
    let package_for = |package: &HeapRootedWord| Package::from_word(package.get());
    if !export {
        package_for(&package).intern(&mut fixture.ctx, &fixture.runtime, "X")?;
        fixture.export(package_for(&package))?;
    }
    for index in 0..6 {
        let name = format!("S{index}");
        package_for(&package).intern(&mut fixture.ctx, &fixture.runtime, &name)?;
        if export {
            let name = fixture.string(&name)?;
            package_for(&package).export(&mut fixture.ctx, &fixture.runtime, name)?;
        }
    }
    if export {
        package_for(&package).intern(&mut fixture.ctx, &fixture.runtime, "X")?;
    }
    let name = fixture.string("X")?;
    let name = HeapRootedWord::new(&fixture.ctx, name)?;
    let expected = package_for(&package).find_symbol(&mut fixture.ctx, name.get())?;
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    let result = if export {
        package_for(&package).export(&mut fixture.ctx, &fixture.runtime, name.get())
    } else {
        package_for(&package).unexport(&mut fixture.ctx, &fixture.runtime, name.get())
    };
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    assert_eq!(
        expected.map(|(_, status)| status),
        Some(if export {
            FindStatus::Internal
        } else {
            FindStatus::External
        })
    );
    assert_eq!(
        package_for(&package).find_symbol(&mut fixture.ctx, name.get())?,
        expected
    );
    Ok(())
}

#[test]
fn failed_export_preserves_internal_symbol() -> Result<(), ObjectError> {
    failed_symbol_move_preserves_status(true)
}

#[test]
fn failed_unexport_preserves_external_symbol() -> Result<(), ObjectError> {
    failed_symbol_move_preserves_status(false)
}

#[test]
fn failed_export_of_inherited_symbol_preserves_inherited_status() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let owner = fixture.package("OWNER")?;
    let owner = HeapRootedWord::new(&fixture.ctx, owner.as_word())?;
    let user = fixture.package("USER")?;
    let user = HeapRootedWord::new(&fixture.ctx, user.as_word())?;
    let package = |word: &HeapRootedWord| Package::from_word(word.get());
    fixture.intern(package(&owner))?;
    assert!(fixture.export(package(&owner))?);
    package(&user).use_package(&mut fixture.ctx, &fixture.runtime, owner.get())?;
    for index in 0..6 {
        let text = format!("E{index}");
        package(&user).intern(&mut fixture.ctx, &fixture.runtime, &text)?;
        let name = fixture.string(&text)?;
        assert!(package(&user).export(&mut fixture.ctx, &fixture.runtime, name)?);
    }
    for index in 0..6 {
        package(&user).intern(&mut fixture.ctx, &fixture.runtime, &format!("S{index}"))?;
    }
    let name = fixture.string("X")?;
    let name = HeapRootedWord::new(&fixture.ctx, name)?;
    let expected = package(&user).find_symbol(&mut fixture.ctx, name.get())?;
    assert_eq!(
        expected.map(|(_, status)| status),
        Some(FindStatus::Inherited)
    );
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    let result = package(&user).export(&mut fixture.ctx, &fixture.runtime, name.get());
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    assert_eq!(
        package(&user).find_symbol(&mut fixture.ctx, name.get())?,
        expected
    );
    Ok(())
}

#[test]
fn failed_external_insertion_preserves_inherited_symbol() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let owner = fixture.package("OWNER")?;
    let owner = HeapRootedWord::new(&fixture.ctx, owner.as_word())?;
    let user = fixture.package("USER")?;
    let user = HeapRootedWord::new(&fixture.ctx, user.as_word())?;
    let package = |word: &HeapRootedWord| Package::from_word(word.get());
    fixture.intern(package(&owner))?;
    assert!(fixture.export(package(&owner))?);
    package(&user).use_package(&mut fixture.ctx, &fixture.runtime, owner.get())?;
    for index in 0..6 {
        let text = format!("S{index}");
        package(&user).intern(&mut fixture.ctx, &fixture.runtime, &text)?;
        let name = fixture.string(&text)?;
        assert!(package(&user).export(&mut fixture.ctx, &fixture.runtime, name)?);
    }
    let name = fixture.string("X")?;
    let name = HeapRootedWord::new(&fixture.ctx, name)?;
    let before = package(&user).find_symbol(&mut fixture.ctx, name.get())?;
    assert_eq!(
        before.map(|(_, status)| status),
        Some(FindStatus::Inherited)
    );
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    let result = package(&user).export(&mut fixture.ctx, &fixture.runtime, name.get());
    fixture
        .ctx
        .thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    assert_eq!(
        package(&user).find_symbol(&mut fixture.ctx, name.get())?,
        before
    );
    Ok(())
}

#[test]
fn direct_export_rejects_conflicts_and_invalid_inputs() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let target = fixture.package("DIRECT-TARGET")?;
    let target = HeapRootedWord::new(&fixture.ctx, target.as_word())?;
    let user = fixture.package("DIRECT-USER")?;
    let user = HeapRootedWord::new(&fixture.ctx, user.as_word())?;
    let package = |word: &HeapRootedWord| Package::from_word(word.get());
    let (present, _) = package(&target).intern(&mut fixture.ctx, &fixture.runtime, "X")?;
    let present = HeapRootedWord::new(&fixture.ctx, present)?;
    let name = fixture.string("X")?;
    let other = ncl_object::make_symbol(&mut fixture.ctx, &fixture.runtime, name)?;
    let other = HeapRootedWord::new(&fixture.ctx, other)?;
    for symbol in [present.get(), other.get()] {
        assert_eq!(
            package(&target).export_absent_symbol(&mut fixture.ctx, &fixture.runtime, symbol),
            Err(ObjectError::PackageConflict)
        );
    }
    let name = ncl_object::symbol_name(&fixture.ctx, present.get())?;
    assert_eq!(
        package(&target).find_symbol(&mut fixture.ctx, name)?,
        Some((present.get(), FindStatus::Internal))
    );
    assert_eq!(
        ncl_object::symbol_package(&fixture.ctx, other.get())?,
        Word::NIL
    );
    assert!(
        package(&target)
            .export_absent_symbol(&mut fixture.ctx, &fixture.runtime, BROKEN)
            .is_err()
    );
    assert!(
        Package::from_word(BROKEN)
            .export_absent_symbol(&mut fixture.ctx, &fixture.runtime, present.get())
            .is_err()
    );
    package(&user).use_package(&mut fixture.ctx, &fixture.runtime, target.get())?;
    package(&user).intern(&mut fixture.ctx, &fixture.runtime, "Y")?;
    let name = fixture.string("Y")?;
    let name = HeapRootedWord::new(&fixture.ctx, name)?;
    let symbol = ncl_object::make_symbol(&mut fixture.ctx, &fixture.runtime, name.get())?;
    let symbol = HeapRootedWord::new(&fixture.ctx, symbol)?;
    assert_eq!(
        package(&target).export_absent_symbol(&mut fixture.ctx, &fixture.runtime, symbol.get()),
        Err(ObjectError::PackageConflict)
    );
    assert_eq!(
        package(&target).find_symbol(&mut fixture.ctx, name.get())?,
        None
    );
    assert_eq!(
        ncl_object::symbol_package(&fixture.ctx, symbol.get())?,
        Word::NIL
    );
    package(&target).intern(&mut fixture.ctx, &fixture.runtime, "Y")?;
    let before = package(&target).find_symbol(&mut fixture.ctx, name.get())?;
    assert_eq!(
        package(&target).export(&mut fixture.ctx, &fixture.runtime, name.get()),
        Err(ObjectError::PackageConflict)
    );
    assert_eq!(
        package(&target).find_symbol(&mut fixture.ctx, name.get())?,
        before
    );
    fixture.corrupt(package(&target), INTERNAL)?;
    assert!(
        package(&target)
            .export_absent_symbol(&mut fixture.ctx, &fixture.runtime, symbol.get())
            .is_err()
    );
    Ok(())
}

#[test]
fn symbol_moves_report_a_corrupt_source_table_count() -> Result<(), ObjectError> {
    const HASH_TABLE_COUNT: usize = 2;
    for export in [true, false] {
        let mut fixture = Fixture::new()?;
        let package = fixture.package("MOVE")?;
        fixture.intern(package)?;
        if !export {
            assert!(fixture.export(package)?);
        }
        let name = fixture.string("X")?;
        let slot = if export { INTERNAL } else { EXTERNAL };
        let source = get(&fixture.ctx, package.as_word(), widetag::PACKAGE, slot)?;
        put(&mut fixture.ctx, source, HASH_TABLE_COUNT, Word::NIL)?;
        let result = if export {
            package.export(&mut fixture.ctx, &fixture.runtime, name)
        } else {
            package.unexport(&mut fixture.ctx, &fixture.runtime, name)
        };
        assert_eq!(result, Err(ObjectError::Layout), "export={export}");
    }
    Ok(())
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
fn truncated_packages_reject_symbol_moves_and_nicknames() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.string("X")?;
    let name = HeapRootedWord::new(&fixture.ctx, name)?;
    let short = allocate(&mut fixture.ctx, &fixture.runtime, widetag::PACKAGE, 1)?;
    put(&mut fixture.ctx, short, LOCK, Word::fixnum(0))?;
    let short = Package::from_word(short);
    assert!(
        short
            .export(&mut fixture.ctx, &fixture.runtime, name.get())
            .is_err()
    );
    assert!(
        short
            .unexport(&mut fixture.ctx, &fixture.runtime, name.get())
            .is_err()
    );
    assert!(
        short
            .add_nickname(&mut fixture.ctx, &fixture.runtime, name.get())
            .is_err()
    );

    let owner = fixture.package("OWNER")?;
    fixture.intern(owner)?;
    let internal = get(&fixture.ctx, owner.as_word(), widetag::PACKAGE, INTERNAL)?;
    let internal = HeapRootedWord::new(&fixture.ctx, internal)?;
    let short = allocate(
        &mut fixture.ctx,
        &fixture.runtime,
        widetag::PACKAGE,
        INTERNAL + 1,
    )?;
    for slot in 0..=INTERNAL {
        put(&mut fixture.ctx, short, slot, Word::NIL)?;
    }
    put(&mut fixture.ctx, short, LOCK, Word::fixnum(0))?;
    put(&mut fixture.ctx, short, INTERNAL, internal.get())?;
    assert!(
        Package::from_word(short)
            .export(&mut fixture.ctx, &fixture.runtime, name.get())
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
