# `std.json` reads half a character as U+FFFD (0.0.25)

```blood
test "half a pair of UTF-16 is no text" {
    let read: Result<str, std.json.Bad> = try std.json.decode<str>("\"\\ud800\"")
    assert read is .Err(_) // fails: it is .Ok("\u{fffd}")
}
```

RFC 8259 leaves this open. Rust's `serde_json` refuses it. Where a signed text has to be read as it was signed, `onset.update.manifest` looks for it before it decodes.
