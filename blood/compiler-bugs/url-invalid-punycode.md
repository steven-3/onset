# `std.url` takes a host with punycode that means nothing (0.0.25)

```blood
test "punycode that cannot be decoded is no host" {
    let read: Option<std.url.Url> = try std.url.parse("https://xn--github-/")
    assert read is .None // fails: the host is "xn--github-"
}
```

The URL standard refuses it, and so does Rust's `url`. Onset compares hosts with a short list, so none of these ever fits.
