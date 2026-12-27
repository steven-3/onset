# `--lto full` ignores `--rt-prefix` (0.0.25)

```blood
// package.blood
Package { name: "small", ffi: Ffi { symbols: ["small_*"] } }
// small.blood
namespace small
@export("small_twice") pub fn twice(x: u32) -> u32 { x * 2 }
```

```sh
blood build small --emit staticlib --lto thin --rt-prefix abc -o small.a # has abc_last_trap_code
blood build small --emit staticlib --lto full --rt-prefix abc -o small.a # still has blood_last_trap_code
```

Onset builds without `--lto full`, which also saved nothing.
