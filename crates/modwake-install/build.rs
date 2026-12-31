fn main() {
    // UnRAR (unrar_sys) calls the registry and crypto APIs but does not ask
    // the linker for advapi32 itself.
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        println!("cargo:rustc-link-lib=advapi32");
    }
}
