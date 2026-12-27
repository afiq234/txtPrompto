//! Lets Linux link against the X11 libraries every desktop already has.
//!
//! The linker looks for `libxcb.so`, a name only the development packages
//! add; the library itself is `libxcb.so.1`. Where just the latter is there,
//! this points the one at the other inside the build folder. Nothing outside
//! it is touched, and with the packages installed it does nothing.

use std::{env, path::Path};

const NEEDED: [(&str, &str); 3] = [
    ("libxcb.so", "libxcb.so.1"),
    ("libxkbcommon.so", "libxkbcommon.so.0"),
    ("libxkbcommon-x11.so", "libxkbcommon-x11.so.0"),
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let var = |name| env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "linux" || var("HOST") != var("TARGET") {
        return;
    }
    let triple = format!("{}-linux-gnu", var("CARGO_CFG_TARGET_ARCH"));
    let dirs = [format!("/usr/lib/{triple}"), format!("/lib/{triple}"), "/usr/lib64".into(), "/usr/lib".into()];
    let find = |file: &str| dirs.iter().map(|d| Path::new(d).join(file)).find(|p| p.exists());
    let out = var("OUT_DIR");
    for (name, real) in NEEDED {
        let link = Path::new(&out).join(name);
        let _ = std::fs::remove_file(&link);
        if find(name).is_none()
            && let Some(real) = find(real)
        {
            #[cfg(unix)]
            let _ = std::os::unix::fs::symlink(real, link);
            #[cfg(not(unix))]
            let _ = (real, link);
        }
    }
    println!("cargo:rustc-link-search=native={out}");
}
