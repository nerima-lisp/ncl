use super::*;
use crate::{CodePtr, ReferenceLayout, Weakness};

const OWNER: TypeTag = TypeTag { widetag: 9 };

/// Turn the errors of the heap API into a test failure message.
trait Checked<T> {
    fn checked(self) -> Result<T, String>;
}

impl<T, E: std::fmt::Debug> Checked<T> for Result<T, E> {
    fn checked(self) -> Result<T, String> {
        self.map_err(|error| format!("{error:?}"))
    }
}

/// Allocate a `CODE`-like object and hand a fresh code range to the heap.
fn managed(heap: &Heap, thread: &mut Thread) -> Result<(Word, usize), String> {
    let owner = heap.alloc(thread, OWNER, 2).checked()?;
    let code: CodePtr = crate::alloc_code(64).checked()?;
    let base = code.address();
    heap.manage_code(code, owner);
    Ok((owner, base))
}

fn owner_is_alive(heap: &Heap, base: usize) -> bool {
    heap.code_owner(base).is_some_and(|owner| {
        let state = heap.lock_state();
        Heap::find(&state, owner).is_some_and(|index| state.objects[index].alive)
    })
}

#[test]
fn code_lives_exactly_as_long_as_its_owner() -> Result<(), String> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread).checked()?;
    let (mut kept, kept_base) = managed(&heap, &mut thread)?;
    let (_, dead_base) = managed(&heap, &mut thread)?;
    let token = thread.push_root(&mut kept);
    let stack = [0_u64; 4];
    thread.read_only_from(&stack);

    heap.collect(true).checked()?;

    assert_eq!(heap.code_owner(kept_base), Some(kept));
    assert_eq!(heap.code_owner(dead_base), None);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_pc_in_a_stack_or_register_keeps_the_code() -> Result<(), String> {
    #[derive(Clone, Copy, Debug)]
    enum Holder {
        Stack,
        ReturnAtRangeEnd,
        CalleeSaved,
        FrameRegister,
    }
    for holder in [
        Holder::Stack,
        Holder::ReturnAtRangeEnd,
        Holder::CalleeSaved,
        Holder::FrameRegister,
    ] {
        let heap = Heap::new(HeapConfig::default());
        let mut thread = Thread::new();
        heap.register_thread(&mut thread).checked()?;
        let (_, base) = managed(&heap, &mut thread)?;
        let pc = u64::try_from(base).checked()?;
        let mut stack = [0_u64; 4];
        match holder {
            Holder::Stack => stack[1] = pc + 8,
            Holder::ReturnAtRangeEnd => stack[1] = pc + 64,
            Holder::CalleeSaved | Holder::FrameRegister => {}
        }
        thread.read_only_from(&stack);
        match holder {
            Holder::CalleeSaved => thread.callee_saved[3] = pc + 8,
            Holder::FrameRegister => thread.frame_registers = vec![Word::from_bits(pc + 8)],
            Holder::Stack | Holder::ReturnAtRangeEnd => {}
        }

        heap.collect(true).checked()?;

        assert!(owner_is_alive(&heap, base), "{holder:?}");
        heap.unregister_thread(&thread);
    }
    Ok(())
}

#[test]
fn an_unreadable_stack_keeps_every_code_object() -> Result<(), String> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread).checked()?;
    let (_, base) = managed(&heap, &mut thread)?;
    thread.read_only_from(&[0; 4]);
    thread.stack_bounds = None;

    heap.collect(true).checked()?;
    assert!(owner_is_alive(&heap, base));

    let stack = [0_u64; 4];
    thread.read_only_from(&stack);
    heap.collect(true).checked()?;
    assert_eq!(heap.code_owner(base), None);
    heap.unregister_thread(&thread);
    Ok(())
}

/// A promoted function object that only a weak pointer reaches stays callable,
/// although the minor collection does not trace it to its young `CODE` object.
#[test]
fn a_minor_collection_keeps_the_code_behind_a_weakly_held_function() -> Result<(), String> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread).checked()?;
    heap.register_layout(
        14,
        ReferenceLayout {
            reference_words: vec![1],
            boxed_from: None,
        },
    )
    .checked()?;
    let (owner, base) = managed(&heap, &mut thread)?;
    let mut function = heap
        .alloc(&mut thread, TypeTag { widetag: 14 }, 1)
        .checked()?;
    heap.write_words(function, &[(1, owner)]);
    let mut weak = heap
        .alloc(&mut thread, TypeTag { widetag: 14 }, 1)
        .checked()?;
    let function_token = thread.push_root(&mut function);
    let weak_token = thread.push_root(&mut weak);
    let stack = [0_u64; 4];
    thread.read_only_from(&stack);
    // A conservative reference pins the `CODE` object in the nursery while the
    // function object ages.
    crate::publish_conservative_root(&mut thread, owner);
    heap.collect(false).checked()?;
    crate::publish_conservative_root(&mut thread, owner);
    heap.collect(false).checked()?;
    heap.write_words(weak, &[(1, function)]);
    heap.make_weak(weak, Weakness::Value);
    let generation = |word| {
        let state = heap.lock_state();
        Heap::find(&state, word).map(|index| state.objects[index].generation)
    };
    assert_eq!(generation(function), Some(2));
    assert_ne!(generation(owner), Some(2));
    heap.lock_state().dirty_cards.clear();
    // Drop the strong reference to the function; the weak one remains.
    let held = function;
    function = Word::NIL;
    thread.read_only_from(&stack);

    heap.collect(false).checked()?;

    assert_eq!(function, Word::NIL);
    assert_eq!(crate::weak_value(&thread, weak), held);
    assert!(owner_is_alive(&heap, base));
    assert!(thread.pop_root(weak_token));
    assert!(thread.pop_root(function_token));
    heap.unregister_thread(&thread);
    Ok(())
}
