//! The directory keeps the rules of a small crate in the kernel's graph:
//! `scan::small` lists them. No state outside a `Directory` is its "no
//! `static`". Its own indexes hash with a seed the caller gives, and
//! nothing the table gives depends on their order (the table's row
//! `same_inputs_any_seed_same_effects`).

#[test]
fn the_crate_keeps_its_rules() {
    let broken = scan::small::broken(env!("CARGO_MANIFEST_DIR").as_ref());
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
