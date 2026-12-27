# The length of a `view [T]` in a struct is refused (0.0.25)

```blood
namespace small
struct Check { said: view [u64] }
fn Check.first(check: Check) -> u64 { check.said[0] }     // works
fn Check.len(check: Check) -> u64 { check.said.len() }    // refused
```

`blood check` answers `[lower] unsupported construct: invalid_bir (rule 33)` and points at the end of the function.

`text/meant.blood` has a `[Word]` in its struct instead, which works.
