fn main() {
    println!("cargo:rerun-if-env-changed=ONSET_BLOOD_LIB_DIR");
    let dir = std::env::var("ONSET_BLOOD_LIB_DIR").expect("run this with `make blood`");
    println!("cargo:rerun-if-changed={dir}/libonset.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=onset");
}
