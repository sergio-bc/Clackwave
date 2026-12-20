use std::path::Path;

fn main() {
    // Windows-only link inputs. On other targets (the Linux port) none of these exist, so the
    // whole block is skipped.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The Windows resource object (icon, manifest, version info) is compiled once with
        // windres (see scripts/build-resource.ps1) and linked here. If it is absent the app
        // still builds and runs, with runtime-set title/icon fallbacks.
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
        // Vendored GDI+ import library (generated with dlltool; see assets/win/gdiplus.def).
        // The rust-mingw sysroot does not ship libgdiplus.a, so we provide it explicitly.
        println!(
            "cargo:rustc-link-search=native={}",
            Path::new(&manifest_dir).join("vendor").display()
        );
        println!("cargo:rerun-if-changed=vendor/libgdiplus.a");
        let res = Path::new(&manifest_dir).join("assets").join("win").join("app_res.o");
        println!("cargo:rerun-if-changed={}", res.display());
        if res.exists() {
            println!("cargo:rustc-link-arg={}", res.display());
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
