use std::path::PathBuf;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_phone_mirror)");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let zip = manifest_dir.join("assets").join("phone_mirror.zip");
    println!("cargo:rerun-if-changed={}", zip.display());
    if zip.is_file() {
        println!("cargo:rustc-cfg=has_embedded_phone_mirror");
        println!("cargo:rustc-env=SMOOVE_PHONE_MIRROR_ZIP={}", zip.display());
    }
}
