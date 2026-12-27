//! Puts the icon inside the Windows program file.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.res");
    println!("cargo:rerun-if-env-changed=TXTPROMTO_LINK_ICON");
    let var = |name| std::env::var(name).unwrap_or_default();
    // MSVC's linker and Zig's take a .res file directly. GNU ld does not.
    let takes_res = var("CARGO_CFG_TARGET_ENV") == "msvc" || !var("TXTPROMTO_LINK_ICON").is_empty();
    if var("CARGO_CFG_TARGET_OS") == "windows" && takes_res {
        println!("cargo:rustc-link-arg-bins={}/assets/icon/icon.res", var("CARGO_MANIFEST_DIR"));
    }
}
