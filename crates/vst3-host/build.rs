fn main() {
    println!("cargo::rustc-check-cfg=cfg(seh_guard)");
    println!("cargo:rerun-if-changed=src/guard.c");
    println!("cargo:rerun-if-changed=src/contain.c");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" && env == "msvc" {
        cc::Build::new().file("src/guard.c").file("src/contain.c").compile("openpt_guard");
        println!("cargo:rustc-cfg=seh_guard");
    }
}
