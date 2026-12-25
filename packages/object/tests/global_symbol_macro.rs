//! Reading the expansion that `DEFINE-SYMBOL-MACRO` records on a property list.

use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, global_symbol_macro, make_cons,
    make_symbol, rplacd, set_symbol_plist,
};

struct Fixture {
    ctx: ThreadContext,
    runtime: Runtime,
    symbol: Word,
    property: Word,
}

impl Fixture {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let symbol = make_symbol(&mut ctx, &runtime, Word::NIL)?;
        let package = runtime.ensure_package(&mut ctx, "NCL")?;
        let (property, _) =
            Package::from_word(package).intern(&mut ctx, &runtime, "SYMBOL-MACRO")?;
        Ok(Self {
            ctx,
            runtime,
            symbol,
            property,
        })
    }

    /// The expansion found after `words` and `tail` become the property list.
    fn expansion(&mut self, words: &[Word], tail: Word) -> Result<Option<Word>, ObjectError> {
        let mut plist = tail;
        for word in words.iter().rev() {
            plist = make_cons(&mut self.ctx, &self.runtime, *word, plist)?;
        }
        set_symbol_plist(&mut self.ctx, self.symbol, plist)?;
        global_symbol_macro(&mut self.ctx, &self.runtime, self.symbol)
    }
}

#[test]
fn the_expansion_is_found_among_other_properties() -> Result<(), ObjectError> {
    let mut f = Fixture::new()?;
    let (property, one, two) = (f.property, Word::fixnum(1), Word::fixnum(2));
    assert_eq!(f.expansion(&[], Word::NIL)?, None);
    assert_eq!(f.expansion(&[one, two], Word::NIL)?, None);
    assert_eq!(f.expansion(&[property, one], Word::NIL)?, Some(one));
    assert_eq!(
        f.expansion(&[one, property, property, Word::NIL], Word::NIL)?,
        Some(Word::NIL)
    );
    Ok(())
}

#[test]
fn an_improper_property_list_ends_the_search() -> Result<(), ObjectError> {
    let mut f = Fixture::new()?;
    let (property, one) = (f.property, Word::fixnum(1));
    assert_eq!(f.expansion(&[], one)?, None);
    assert_eq!(f.expansion(&[property], Word::NIL)?, None);
    assert_eq!(f.expansion(&[one, one], one)?, None);
    Ok(())
}

#[test]
fn a_circular_property_list_ends_the_search() -> Result<(), ObjectError> {
    let mut f = Fixture::new()?;
    let one = Word::fixnum(1);
    for pairs in 1..=5 {
        let last = make_cons(&mut f.ctx, &f.runtime, one, Word::NIL)?;
        let mut cycle = make_cons(&mut f.ctx, &f.runtime, one, last)?;
        for _ in 1..pairs {
            let rest = make_cons(&mut f.ctx, &f.runtime, one, cycle)?;
            cycle = make_cons(&mut f.ctx, &f.runtime, one, rest)?;
        }
        rplacd(&mut f.ctx, last, cycle)?;
        assert_eq!(f.expansion(&[], cycle)?, None, "{pairs} pairs");
        assert_eq!(f.expansion(&[one, one], cycle)?, None, "{pairs} pairs");
    }
    Ok(())
}

#[test]
fn only_a_symbol_has_an_expansion() -> Result<(), ObjectError> {
    let mut f = Fixture::new()?;
    assert_eq!(
        global_symbol_macro(&mut f.ctx, &f.runtime, Word::fixnum(1)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        global_symbol_macro(&mut f.ctx, &f.runtime, Word::NIL)?,
        None
    );
    Ok(())
}
