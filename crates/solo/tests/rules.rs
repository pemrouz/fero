//! The server alone keeps the rules of a small crate: `scan::small` lists
//! them. It stands on the kernel too, which it steps.

#[test]
fn the_crate_keeps_its_rules() {
    let broken = scan::small::broken_on(env!("CARGO_MANIFEST_DIR").as_ref(), &["kernel", "wire"]);
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
