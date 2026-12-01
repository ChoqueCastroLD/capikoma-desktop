//! On Windows the exe carries its icon (assets/capikoma.rc; cross-built from Linux it goes through llvm-rc).

fn main() {
    println!("cargo:rerun-if-changed=assets/capikoma.rc");
    println!("cargo:rerun-if-changed=../installer/capikoma.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/capikoma.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
