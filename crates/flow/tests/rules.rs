//! flow sits in the kernel's graph, so it keeps a small crate's rules
//! there: `scan::small` lists them. No state outside a `Links` is its "no
//! `static`".

#[test]
fn the_crate_keeps_its_rules() {
    let broken = scan::small::broken(env!("CARGO_MANIFEST_DIR").as_ref());
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
