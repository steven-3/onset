# A thread that a layer starts may not use `std.sys.Clock` when the layer has a parameter (0.0.25)

```blood
namespace thread_in_layer

service Work { fn go() }

fn work(ns: u64) needs { std.sys.Clock } { std.time.sleep(std.time.nanos(ns)) }

fn start(ns: u64) needs { std.sys.Threads, std.sys.Clock } {
    match move std.sys.Thread.spawn(ns, std.sys.Thread.Options {}, { move ns => work(ns) }) {
        .Ok(thread) => std.sys.Thread.join(move thread)
        .Err(refused) => { let std.sys.Thread.SpawnError { .. } = move refused }
    }
}

layer Work.Live(ns: u64): Work needs { std.sys.Threads, std.sys.Clock } { fn go() { start(ns) } }

test "a thread that a layer starts may sleep" { provide { Work.Live(1), std.sys.Threads.Live, std.sys.Clock.Live } { Work.go() } }
```

`blood check` refuses the test: "a dedicated thread cannot reach a layer with state `param 0`". The thread does not reach `Work.Live`, only `std.sys.Clock`, whose layer has no state. Without the parameter it is accepted, and so it is with an `extern service` in place of the clock.

`onset.os.mac.clock.sleep` calls `usleep` for this reason.
