// The selector of an argument whose class does not need a search. The class
// generation covers what the class table says about these types.
const FIXNUM_SELECTOR: Word = Word::fixnum(1);
const CONS_SELECTOR: Word = Word::fixnum(2);
const NULL_SELECTOR: Word = Word::fixnum(3);

/// Fields of a dispatch cache before the property fields.
const CACHE_FIELDS: usize = 14;
const CACHE_PROPERTIES: usize = DISPATCH_PROPERTIES.len();
const CACHE_LENGTH: usize = CACHE_FIELDS + 3 * CACHE_PROPERTIES;
/// The first of the fields that a new entry replaces: the entries, and then the
/// number of their words.
const CACHE_ENTRIES: usize = 11;
/// The first of the fields that depend on the conses of the property list: its
/// head, and then the cons that holds each of the properties.
const CACHE_PLIST: usize = 13;

/// Fields of a cache entry after its selector.
const ENTRY_FIELDS: usize = 5;

type PropertyWords = [Word; CACHE_PROPERTIES];

/// A dispatch cache, read under one heap lock. The words are not roots.
///
/// It is valid while the class generation, the property list of the method
/// combination and the properties are the ones it was made with.
struct DispatchCache {
    generation_cell: Word,
    generation: Word,
    /// The name of the method combination, or `NIL` for the default one.
    combination: Word,
    combination_plist: Word,
    /// The number of leading arguments that methods specialize.
    positions: usize,
    required: usize,
    /// The number of required and optional parameters.
    positional: usize,
    variadic: bool,
    /// The position and the value of each `EQL` specializer, or `NIL`.
    eql_values: Word,
    eql_length: usize,
    entries: Word,
    entries_length: usize,
    plist: Word,
    cells: PropertyWords,
    values: PropertyWords,
    keys: PropertyWords,
}

impl DispatchCache {
    /// The words of the cache, or `None` when `vector` is not one: the first
    /// field of a cache is the `indicator` that it has on the property list.
    fn read(
        ctx: &ThreadContext,
        vector: Word,
        indicator: Word,
    ) -> Result<Option<Self>, ObjectError> {
        if vector == Word::NIL || vector.is_cons() || vector.is_fixnum() {
            return Ok(None);
        }
        let tag = ncl_object::widetag::SIMPLE_VECTOR;
        let Ok(words) = ctx.read_object_words(vector, tag, 1..CACHE_LENGTH + 1) else {
            return Ok(None);
        };
        let Some((
            &[
                key,
                generation_cell,
                generation,
                combination,
                combination_plist,
                positions,
                required,
                positional,
                variadic,
                eql_values,
                eql_length,
                entries,
                entries_length,
                plist,
            ],
            properties,
        )) = words.split_first_chunk::<CACHE_FIELDS>()
        else {
            return Err(ObjectError::Layout);
        };
        if key != indicator {
            return Ok(None);
        }
        let [cells, values, keys] = properties.as_chunks::<CACHE_PROPERTIES>().0 else {
            return Err(ObjectError::Layout);
        };
        Ok(Some(Self {
            generation_cell,
            generation,
            combination,
            combination_plist,
            positions: word_count(positions)?,
            required: word_count(required)?,
            positional: word_count(positional)?,
            variadic: variadic != Word::NIL,
            eql_values,
            eql_length: word_count(eql_length)?,
            entries,
            entries_length: word_count(entries_length)?,
            plist,
            cells: *cells,
            values: *values,
            keys: *keys,
        }))
    }

    fn eql_words(&self, ctx: &ThreadContext) -> Result<Vec<Word>, ObjectError> {
        part_words(ctx, self.eql_values, self.eql_length)
    }

    fn entry_words(&self, ctx: &ThreadContext) -> Result<Vec<Word>, ObjectError> {
        part_words(ctx, self.entries, self.entries_length)
    }

    /// The number of words of an entry: a selector of two words for each
    /// specialized argument, and the `ENTRY_FIELDS`.
    const fn entry_width(&self) -> usize {
        2 * self.positions + ENTRY_FIELDS
    }
}

/// The first `length` elements of `vector`, which is `NIL` when it has none.
fn part_words(ctx: &ThreadContext, vector: Word, length: usize) -> Result<Vec<Word>, ObjectError> {
    if length == 0 {
        return Ok(Vec::new());
    }
    ctx.read_object_words(vector, ncl_object::widetag::SIMPLE_VECTOR, 1..length + 1)
}

/// The conses of `plist` that hold the properties `keys`, and their values;
/// `NIL` stands for an absent one.
fn property_cells(
    ctx: &ThreadContext,
    mut plist: Word,
    keys: PropertyWords,
) -> Result<(PropertyWords, PropertyWords), ObjectError> {
    let mut cells = [Word::NIL; CACHE_PROPERTIES];
    let mut values = [Word::NIL; CACHE_PROPERTIES];
    while plist != Word::NIL {
        let indicator = car(ctx, plist)?;
        let value_cell = cdr(ctx, plist)?;
        for ((key, cell), value) in keys.iter().zip(&mut cells).zip(&mut values) {
            if *key == indicator {
                *cell = value_cell;
                *value = car(ctx, value_cell)?;
            }
        }
        plist = cdr(ctx, value_cell)?;
    }
    Ok((cells, values))
}

/// The dispatch cache on `plist` and its vector, whether or not it is valid.
fn stored_dispatch_cache(
    ctx: &ThreadContext,
    mut plist: Word,
) -> Result<Option<(Word, DispatchCache)>, ObjectError> {
    while plist.is_cons() {
        let indicator = car(ctx, plist)?;
        let value_cell = cdr(ctx, plist)?;
        let value = car(ctx, value_cell)?;
        if let Some(cache) = DispatchCache::read(ctx, value, indicator)? {
            return Ok(Some((value, cache)));
        }
        plist = cdr(ctx, value_cell)?;
    }
    Ok(None)
}

/// The valid dispatch cache of the generic function `name`.
fn current_dispatch_cache(
    ctx: &mut ThreadContext,
    name: Word,
) -> Result<Option<(Word, DispatchCache)>, ObjectError> {
    let plist = ncl_object::symbol_plist(ctx, name)?;
    let Some((vector, cache)) = stored_dispatch_cache(ctx, plist)? else {
        return Ok(None);
    };
    if car(ctx, cache.generation_cell)? != cache.generation
        || combination_plist(ctx, cache.combination)? != cache.combination_plist
    {
        return Ok(None);
    }
    if plist == cache.plist {
        for (cell, value) in cache.cells.into_iter().zip(cache.values) {
            if car(ctx, cell)? != value {
                return Ok(None);
            }
        }
        return Ok(Some((vector, cache)));
    }
    let (cells, values) = property_cells(ctx, plist, cache.keys)?;
    if values != cache.values {
        return Ok(None);
    }
    // The property list has another property. The next call finds the same conses.
    let fields = std::iter::once(plist).chain(cells).collect::<Vec<_>>();
    ctx.write_object_words(
        vector,
        ncl_object::widetag::SIMPLE_VECTOR,
        1 + CACHE_PLIST,
        fields.into_iter(),
    )?;
    Ok(Some((vector, cache)))
}

/// The property list of the name of a method combination, which holds what
/// `DEFINE-METHOD-COMBINATION` defines.
fn combination_plist(ctx: &ThreadContext, combination: Word) -> Result<Word, ObjectError> {
    if combination == Word::NIL {
        return Ok(Word::NIL);
    }
    ncl_object::symbol_plist(ctx, combination)
}

/// What stands for the class of `argument` in a selector, unless that takes a
/// search in the class table.
fn direct_selector(ctx: &ThreadContext, argument: Word) -> Option<Word> {
    if argument.is_fixnum() {
        return Some(FIXNUM_SELECTOR);
    }
    if argument == Word::NIL {
        return Some(NULL_SELECTOR);
    }
    if argument.is_cons() {
        return Some(CONS_SELECTOR);
    }
    instance_class(ctx, Instance::from_word(argument)).ok()
}

/// The place among `eql_words` of the value that `argument` matches at
/// `position`, or `NIL`.
fn eql_selector(
    ctx: &ThreadContext,
    eql_words: &[Word],
    position: usize,
    argument: Word,
) -> Result<Word, ObjectError> {
    let position = count_word(position)?;
    let matches = |value: Word| {
        value == argument
            || !value.is_fixnum()
                && !argument.is_fixnum()
                && ncl_lib_numbers::eql_words(ctx, argument, value)
    };
    eql_words
        .as_chunks::<2>()
        .0
        .iter()
        .position(|[at, value]| *at == position && matches(*value))
        .map_or(Ok(Word::NIL), count_word)
}

/// What decides the applicable methods of a call: for each specialized argument
/// what stands for its class, and then its `eql_selector`. `classes` are used
/// instead of the `direct_selector` of the arguments when they are known.
/// `None` when an argument has no `direct_selector` or is not supplied.
fn dispatch_selector(
    ctx: &ThreadContext,
    cache: &DispatchCache,
    arguments: &[Word],
    classes: Option<&[Word]>,
) -> Result<Option<Vec<Word>>, ObjectError> {
    let Some(specialized) = arguments.get(..cache.positions) else {
        return Ok(None);
    };
    let eql_words = cache.eql_words(ctx)?;
    let mut selector = Vec::with_capacity(2 * specialized.len());
    for (position, argument) in specialized.iter().copied().enumerate() {
        let class = classes.map_or_else(
            || direct_selector(ctx, argument),
            |classes| classes.get(position).copied(),
        );
        let Some(class) = class else {
            return Ok(None);
        };
        selector.push(class);
        selector.push(eql_selector(ctx, &eql_words, position, argument)?);
    }
    Ok(Some(selector))
}

/// The fields after the selector of the entry for `selector`.
fn find_dispatch_entry(
    cache: &DispatchCache,
    entries: &[Word],
    selector: &[Word],
) -> Option<[Word; ENTRY_FIELDS]> {
    entries
        .chunks_exact(cache.entry_width())
        .find_map(|entry| entry.strip_prefix(selector))
        .and_then(|fields| fields.first_chunk().copied())
}

/// Whether the call surely passes `check_generic_call`. A call that may not
/// pass goes through that function, which reports the error.
///
/// `keywords` are the keywords that the call accepts: a simple vector, `T` for
/// any keyword, or fixnum 0 when the arguments are not keyword arguments.
fn dispatch_entry_accepts(
    ctx: &ThreadContext,
    cache: &DispatchCache,
    keywords: Word,
    arguments: &[Word],
) -> Result<bool, ObjectError> {
    if arguments.len() < cache.required {
        return Ok(false);
    }
    let Some(rest) = arguments
        .get(cache.positional..)
        .filter(|rest| !rest.is_empty())
    else {
        return Ok(true);
    };
    if !cache.variadic {
        return Ok(false);
    }
    if keywords == Word::fixnum(0) {
        return Ok(true);
    }
    let (pairs, remainder) = rest.as_chunks::<2>();
    if !remainder.is_empty() || keywords == Word::TRUE {
        return Ok(remainder.is_empty());
    }
    let accepted = simple_vector_words(ctx, keywords)?;
    Ok(pairs.iter().all(|[key, _]| accepted.contains(key)))
}

/// What the dispatch cache says about a call.
enum CacheLookup {
    /// An earlier call with the same selector stored this, and the arguments
    /// surely pass `check_generic_call`.
    Found(SelectedCall),
    /// The classes of this many arguments decide.
    NeedsClasses(usize),
    Missing,
}

fn cached_call(
    ctx: &mut ThreadContext,
    name: Word,
    arguments: &[Word],
    classes: Option<&[Word]>,
) -> Result<CacheLookup, ObjectError> {
    let Some((_, cache)) = current_dispatch_cache(ctx, name)? else {
        return Ok(CacheLookup::Missing);
    };
    if arguments.len() < cache.positions {
        return Ok(CacheLookup::Missing);
    }
    let Some(selector) = dispatch_selector(ctx, &cache, arguments, classes)? else {
        return Ok(CacheLookup::NeedsClasses(cache.positions));
    };
    let entries = cache.entry_words(ctx)?;
    let Some([keywords, is_core, function, next, builtin]) =
        find_dispatch_entry(&cache, &entries, &selector)
    else {
        return Ok(CacheLookup::Missing);
    };
    if !dispatch_entry_accepts(ctx, &cache, keywords, arguments)? {
        return Ok(CacheLookup::Missing);
    }
    Ok(CacheLookup::Found(if is_core == Word::NIL {
        SelectedCall::Method {
            function,
            next,
            builtin: builtin != Word::NIL,
        }
    } else {
        SelectedCall::Core(function)
    }))
}

/// What stands for the class of each of the first `count` arguments in a selector.
fn selector_classes<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: &ncl_object::HandleVec<'ctx>,
    count: usize,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let mut classes = scope.root_many(&[]);
    for argument in arguments.iter().copied().take(count) {
        let argument = scope.get(argument).as_word();
        let class = match direct_selector(scope.context(), argument) {
            Some(class) => class,
            None => class_of(scope.context_mut(), runtime, argument)?,
        };
        classes.push(scope, Local::from_word(class));
    }
    Ok(classes)
}

#[cfg(test)]
#[path = "tests/dispatch_lookup_tests.rs"]
mod dispatch_lookup_tests;
