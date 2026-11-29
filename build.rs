// Links the app icon into Tock.exe. tools/make_icon.py makes both files:
// a COFF object for GNU ld (MinGW) and a .res for the MSVC linker.
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let file = dir.join(if gnu { "tock-res.o" } else { "tock.res" });
    println!("cargo:rerun-if-changed={}", file.display());
    println!("cargo:rustc-link-arg-bins={}", file.display());
}
