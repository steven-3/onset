//! Writes the Swift bindings of a built library. It has its own crate so that a change in the
//! engine does not compile the engine a second time to run it.

fn main() {
    uniffi::uniffi_bindgen_swift();
}
