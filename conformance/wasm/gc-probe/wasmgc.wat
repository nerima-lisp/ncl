(module
  (type $Node (struct (field i32) (field (ref null $Node))))
  (global $allocations (mut i32) (i32.const 0))

  (func $allocate (param $value i32) (param $next (ref null $Node))
      (result (ref $Node))
    (global.set $allocations (i32.add (global.get $allocations) (i32.const 1)))
    (struct.new $Node (local.get $value) (local.get $next)))

  (func $list (param $n i32) (result (ref null $Node))
    (local $head (ref null $Node))
    (local $i i32)
    (loop $loop
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (local.set $head (call $allocate (local.get $i) (local.get $head)))
      (br_if $loop (i32.lt_u (local.get $i) (local.get $n))))
    (local.get $head))

  (func $check (param $head (ref null $Node)) (param $n i32) (result i32)
    (local $sum i32)
    (loop $loop
      (if (ref.is_null (local.get $head)) (then unreachable))
      (if (i32.ne (struct.get $Node 0 (local.get $head)) (local.get $n)) (then unreachable))
      (local.set $sum (i32.add (local.get $sum) (local.get $n)))
      (local.set $head (struct.get $Node 1 (local.get $head)))
      (local.set $n (i32.sub (local.get $n) (i32.const 1)))
      (br_if $loop (local.get $n)))
    (if (i32.eqz (ref.is_null (local.get $head))) (then unreachable))
    (local.get $sum))

  (func (export "run") (result i32 i32 i32)
    (local $root (ref null $Node))
    (local $i i32)
    (local $root-sum i32)
    (local $discarded-sum i32)
    (global.set $allocations (i32.const 0))

    (local.set $root (call $list (i32.const 32)))
    (loop $loop
      (local.set $discarded-sum (i32.add (local.get $discarded-sum)
        (call $check (call $list (i32.const 128)) (i32.const 128))))

      (local.set $root-sum (i32.add (local.get $root-sum)
        (call $check (local.get $root) (i32.const 32))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $loop (i32.lt_u (local.get $i) (i32.const 2048))))
    (global.get $allocations)
    (local.get $root-sum)
    (local.get $discarded-sum))

)
