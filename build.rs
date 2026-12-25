use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(tramavelo_pico)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
        || env::var("CARGO_CFG_TARGET_ENDIAN").as_deref() != Ok("little")
        || !matches!(
            env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
            Ok("x86_64" | "aarch64")
        )
    {
        return;
    }
    let sources = Path::new("vendor/pico/lib");
    println!("cargo:rerun-if-changed={}", sources.display());
    println!("cargo:rerun-if-changed=build.rs");
    let mut files: Vec<_> = fs::read_dir(sources)
        .expect("pinned vendored Pico sources")
        .map(|e| e.expect("Pico source entry").path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "c"))
        .collect();
    files.sort_unstable();
    assert_eq!(files.len(), 29, "incomplete vendored Pico library");
    cc::Build::new()
        .files(files)
        .include(sources)
        .std("gnu11")
        .flag("-include")
        .flag("stdint.h")
        .flag_if_supported("-fwrapv")
        .warnings(false)
        .compile("tramavelo_pico");
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rustc-cfg=tramavelo_pico");
}
