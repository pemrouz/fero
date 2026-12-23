//! The runner of plants can fail: each way a table can miss a rule is
//! told. One test, since the switch is one for the process.
#![cfg(all(feature = "plants", feature = "switch"))]

use rule::plants::Plants;
use rule::rule;
use std::panic::{catch_unwind, set_hook, take_hook};

const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/plants.rs");

fn held() -> Result<(), String> {
    let ok = rule!("test.held", true, off = false);
    ok.then_some(()).ok_or_else(|| "not held".into())
}

fn stops() -> Result<(), String> {
    let ok = rule!("test.held", true, off = false);
    assert!(ok, "stopped");
    Ok(())
}

fn blind() -> Result<(), String> {
    Ok(())
}

fn red() -> Result<(), String> {
    Err("red".into())
}

/// What a check says, or nothing when all is well.
fn said(plants: &Plants) -> Option<String> {
    let hook = take_hook();
    set_hook(Box::new(|_| {}));
    let got = catch_unwind(core::panic::AssertUnwindSafe(|| plants.check()));
    set_hook(hook);
    got.err().map(|why| why.downcast_ref::<String>().expect("a message").clone())
}

#[test]
fn a_rule_no_row_sees_is_told() {
    const GOOD: Plants =
        Plants { src: SRC, plants: &[("test.held", "held")], tables: &[&[("held", held)]], ..Plants::NONE };
    assert_eq!(said(&GOOD), None);
    let told = |plants: Plants, what: &str| {
        let why = said(&plants).unwrap_or_else(|| panic!("nothing told, where {what:?} was due"));
        assert!(why.contains(what), "{why}");
    };
    told(Plants { tables: &[&[("held", held), ("red", red)]], ..GOOD }, "red with every rule on:\nred: red");
    told(Plants { tables: &[&[("held", blind)]], ..GOOD }, "test.held: held Green");
    told(Plants { tables: &[&[("held", stops)]], ..GOOD }, "test.held: held Panicked");
    told(Plants { tables: &[&[]], ..GOOD }, "test.held: no row held");
    told(Plants { plants: &[], ..GOOD }, "the ids with a plant");
    told(Plants { plants: &[("test.held", "held"), ("test.gone", "held")], ..GOOD }, "the ids with a plant");
}
