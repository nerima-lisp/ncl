#![expect(clippy::unwrap_used, reason = "tests assert stream behavior")]
//! OPEN accepts pathname objects through standard library registration.
use ncl_object::{FunctionObject, Runtime, ThreadContext, Word, make_string};

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    let f = FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
    runtime.call_builtin(ctx, f, args).unwrap()
}

#[test]
fn open_pathname_reads_and_writes() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();
    let path = std::env::temp_dir().join(format!("ncl-open-pathname-{}", std::process::id()));
    std::fs::write(&path, "abc").unwrap();
    let mut name: Word = make_string(
        &mut ctx,
        &runtime,
        &path.to_string_lossy().chars().collect::<Vec<_>>(),
    )
    .unwrap();
    let root = ncl_object::push_root(&mut ctx, &mut name);
    let mut pathname = call(&runtime, &mut ctx, "PATHNAME", &[name]);
    let pathname_root = ncl_object::push_root(&mut ctx, &mut pathname);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut stream = call(&runtime, &mut ctx, "OPEN", &[pathname]);
    let stream_root = ncl_object::push_root(&mut ctx, &mut stream);
    assert_eq!(
        call(&runtime, &mut ctx, "READ-CHAR", &[stream]).as_character(),
        Some(u32::from('a'))
    );
    call(&runtime, &mut ctx, "CLOSE", &[stream]);
    assert!(ncl_object::pop_root(&mut ctx, stream_root));
    ctx.set_gc_stress(false);
    let mut string_stream = call(&runtime, &mut ctx, "OPEN", &[name]);
    let string_stream_root = ncl_object::push_root(&mut ctx, &mut string_stream);
    call(&runtime, &mut ctx, "CLOSE", &[string_stream]);
    assert!(ncl_object::pop_root(&mut ctx, string_stream_root));
    let keyword = ncl_object::Package::from_word(runtime.find_package(&ctx, "KEYWORD").unwrap());
    let direction = keyword.intern(&mut ctx, &runtime, "DIRECTION").unwrap().0;
    let output = keyword.intern(&mut ctx, &runtime, "OUTPUT").unwrap().0;
    let mut stream = call(&runtime, &mut ctx, "OPEN", &[pathname, direction, output]);
    let stream_root = ncl_object::push_root(&mut ctx, &mut stream);
    call(
        &runtime,
        &mut ctx,
        "WRITE-CHAR",
        &[Word::character(u32::from('z')), stream],
    );
    call(&runtime, &mut ctx, "CLOSE", &[stream]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "z");
    assert!(ncl_object::pop_root(&mut ctx, stream_root));
    assert!(ncl_object::pop_root(&mut ctx, pathname_root));
    assert!(ncl_object::pop_root(&mut ctx, root));
    std::fs::remove_file(path).unwrap();
}
