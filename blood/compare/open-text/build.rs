//! Copies `inflect-text` and opens it: `mod x;` becomes `pub mod x;`, and `pub(crate)` and
//! `pub(super)` become `pub`. The code is the same otherwise. A function without any `pub` stays
//! closed: compare what calls it.

use std::path::Path;

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let name = entry.unwrap().file_name();
            copy(&from.join(&name), &to.join(&name));
        }
    } else if from.extension().is_some_and(|end| end == "rs") {
        let source = std::fs::read_to_string(from).unwrap();
        let open: String = source
            .lines()
            // `include!` takes no notes about the file itself.
            .filter(|line| !line.starts_with("//!"))
            .map(|line| {
                let line = line
                    .replace("pub(crate) ", "pub ")
                    .replace("pub(super) ", "pub ");
                if line.starts_with("mod ") && line.ends_with(';') {
                    format!("pub {line}\n")
                } else {
                    line + "\n"
                }
            })
            .collect();
        std::fs::write(to, open).unwrap();
    } else {
        std::fs::copy(from, to).unwrap();
    }
}

fn main() {
    let source = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../../crates/inflect-text");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("crate");
    let _ = std::fs::remove_dir_all(&out);
    for part in ["src", "data"] {
        println!("cargo:rerun-if-changed={}", source.join(part).display());
        copy(&source.join(part), &out.join(part));
    }
}
