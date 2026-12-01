//! A real release against the real public key (Capikoma Desktop 2.0.x's), when one is at hand:
//!   CAPIKOMA_SETUP=<setup.exe> CAPIKOMA_VERSION=<v> cargo test --test real_key -- --ignored
//! (<setup.exe>.sig beside it, as desktop-release.sh and native-release.sh leave them).

#[test]
#[ignore]
fn release_verifies_with_the_real_key() {
    let setup = std::env::var("CAPIKOMA_SETUP").expect("CAPIKOMA_SETUP");
    let version = std::env::var("CAPIKOMA_VERSION").expect("CAPIKOMA_VERSION");
    let data = std::fs::read(&setup).unwrap();
    let sig = std::fs::read_to_string(format!("{setup}.sig")).unwrap();
    capikoma_update::signature::verify(&data, &sig, capikoma_update::signature::PUBLIC_KEY, &version).unwrap();
}
