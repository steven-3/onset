//! Copies a crate and opens it: `open-text` is `inflect-text`. `mod x;` becomes `pub mod x;`, and
//! `pub(crate)` and `pub(super)` become `pub`. The code is the same otherwise. A function without
//! any `pub` stays closed: compare what calls it, or add an `inside/<module>.rs` next to the
//! `Cargo.toml`. That becomes `pub mod inside` in the module and sees all of it.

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
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let here = Path::new(&here);
    let name = std::env::var("CARGO_PKG_NAME").unwrap();
    let source = here
        .join("../../../crates")
        .join(name.replace("open-", "inflect-"));
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("crate");
    let _ = std::fs::remove_dir_all(&out);
    for part in ["src", "data"] {
        if !source.join(part).exists() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", source.join(part).display());
        copy(&source.join(part), &out.join(part));
    }
    // The speech crate reads two lists of its neighbour by path.
    let lists = here.join("../../../crates/inflect-text/data");
    copy(&lists, &out.join("../inflect-text/data"));
    let inside = here.join("inside");
    if inside.exists() {
        println!("cargo:rerun-if-changed={}", inside.display());
        open(&inside, &out.join("src"));
    }
}

/// Adds each file below `inside` to the module of the same place.
fn open(inside: &Path, modules: &Path) {
    for entry in std::fs::read_dir(inside).unwrap() {
        let entry = entry.unwrap();
        let module = modules.join(entry.file_name());
        if entry.path().is_dir() {
            open(&entry.path(), &module);
            continue;
        }
        let more = std::fs::read_to_string(entry.path()).unwrap();
        let all = std::fs::read_to_string(&module).unwrap();
        let all = format!("{all}\npub mod inside {{\nuse super::*;\n{more}}}\n");
        std::fs::write(module, all).unwrap();
    }
}
