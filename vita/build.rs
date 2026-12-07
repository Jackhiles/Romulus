fn main() {
    println!("cargo:rerun-if-changed=vita-pad.ld");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("vita") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
        println!("cargo:rustc-link-arg=-Wl,-T,{dir}/vita-pad.ld");
    }
}
