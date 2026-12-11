//! Links the static libghostty-vt when the `ghostty` feature is on.

fn main() {
    println!("cargo:rerun-if-env-changed=HIVE_GHOSTTY_VT_LIB");
    if std::env::var_os("CARGO_FEATURE_GHOSTTY").is_none() {
        return;
    }
    let dir = std::env::var("HIVE_GHOSTTY_VT_LIB").expect(
        "the ghostty feature needs HIVE_GHOSTTY_VT_LIB: the directory holding libghostty-vt.a",
    );
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=ghostty-vt");
}
