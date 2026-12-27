//! Finds the case files, so that a new module touches no file another one uses:
//! `cases/core/ids.rs` with its twin `ids.blood` is the module `core.ids`.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=ONSET_BLOOD_LIB_DIR");
    let dir = std::env::var("ONSET_BLOOD_LIB_DIR").expect("run this with `make blood`");
    println!("cargo:rerun-if-changed={dir}/libcompare.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=compare");

    let cases = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("cases");
    let mut files = Vec::new();
    rust_files(&cases, &mut files);
    files.sort();
    let (mut modules, mut table) = (String::new(), String::new());
    for file in files {
        let path = file.strip_prefix(&cases).unwrap().with_extension("");
        let parts: Vec<_> = path.iter().map(|part| part.to_str().unwrap()).collect();
        let (name, ident) = (parts.join("."), parts.join("_"));
        writeln!(
            modules,
            "#[path = {file:?}]\nmod {ident};\nunsafe extern \"C\" {{ fn compare_{ident}(name: *const u8, name_len: usize, input: *const u8, input_len: usize, time: bool, out: *mut u8, cap: usize) -> u64; }}"
        )
        .unwrap();
        writeln!(table, "    (\"{name}\", {ident}::cases, compare_{ident}),").unwrap();
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("modules.rs");
    std::fs::write(
        out,
        format!("{modules}\nconst MODULES: &[(&str, fn(&mut table::Module), table::Blood)] = &[\n{table}];\n"),
    )
    .unwrap();
}
