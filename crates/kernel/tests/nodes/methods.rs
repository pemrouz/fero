//! N-methods (spec/METHODS.md picks 15 and 19): a resource opened with
//! methods, call 8's options holding their names.
//!
//! - T2: a client's plain write, a remove and a bare mark are
//!   `methods-only`, with those names, where they are received, whoever
//!   leads and with no leader known, under each thread setting: no
//!   record, nothing forwarded. A call, a hint, an own ask and one a
//!   member forwards pass; with no names every write does. That the
//!   settings a founding logs leave the names out is `opener`'s O16.

use super::call::call;
use super::*;
use kernel::Threads;
use wire::code::METHODS_ONLY;
use wire::tape::Hand;

/// Call 8's options with the names `methods`, a field before it and one
/// after.
pub(super) fn options(methods: &str) -> Vec<u8> {
    let field = |n: &str, v| (String::from(n), v);
    let mut out = Vec::new();
    let all = vec![
        field("rows", Value::Text("grouped".into())),
        field("methods", Value::Text(methods.into())),
        field("other", Value::Int(1)),
    ];
    put_value(&mut out, &Value::Object(all));
    out
}

/// A Node of `threads` with `NAME` open as resource 1 with `options`: by
/// call 8, or by form 10 of the group its thread holds.
pub(super) fn opened(threads: Threads, options: &[u8]) -> T {
    let mut t = T::made(&NodeOpts { threads, ..OPTS });
    if let Threads::Group { thread } = threads {
        t.tick(1);
        let group = u16::try_from(thread).unwrap();
        t.step(NodeIn::Hand(Hand::Open { resource: 1, group, id: id(), founds: false, name: NAME, options }));
    } else {
        t.step(NodeIn::Line(LineCall::Open { name: NAME, options }));
        assert_eq!(t.out.line, 1);
    }
    t
}

/// The reason of each answer the last step sent on `link`.
fn reasons(t: &T, link: u32) -> Vec<Option<String>> {
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|f| f.0 == link) {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
            out.push(wire::answer::answer(m.flags, m.body, &mut keys).unwrap().reason.map(String::from));
        }
    }
    out
}

fn hint(ask: u64) -> W {
    W { kind: AskKind::Hint, ..w(ask, 0, 1) }
}

/// A plain write, a remove, a deriver's marked write and a bare mark, from
/// ask `ask` on, the first with a check.
fn plain(ask: u64) -> [W; 4] {
    [
        w(ask, 0, 1),
        W { remove: true, ..w(ask + 1, 0, 2).plain() },
        W { marked: true, ..w(ask + 2, 0, 3).plain() },
        W { mark: true, ..w(ask + 3, 0, 4).plain() },
    ]
}

#[test]
fn t2_a_client_s_plain_write_or_mark_is_methods_only_where_it_is_received() {
    let refused = |hints| {
        let said = |ask| a(1, ask, METHODS_ONLY).sent();
        [a(1, 7, METHODS_ONLY).hints(hints).sent(), said(8), said(9), said(10)]
    };
    let named = vec![Some(String::from("add, clear")); 4];
    for threads in [Threads::One, Threads::Group { thread: 0 }] {
        let mut t = opened(threads, &options("add, clear"));
        t.client(1);
        t.member(2, PEER);
        assert_eq!(t.send(1, &plain(7)), refused(NONE), "no leader known, {threads:?}");
        assert_eq!(reasons(&t, 1), named);
        t.gain(0, 1);
        assert_eq!(t.send(1, &plain(7)), refused(ME_0), "this copy leads");
        assert_eq!(reasons(&t, 1), named);
        assert_eq!(t.proposed(), [], "no record");
        // A hint is answered, and a write a member forwards judged.
        assert_eq!(t.send(1, &[hint(12)]), [a(1, 12, DONE).hints(ME_0).sent()]);
        assert_eq!(t.send(2, &[W { copy: 1, stream: 6, ..w(1, 0, 1).plain() }]), []);
        assert_eq!(t.proposed().len(), 1);
        // Another leads: nothing is forwarded.
        let mut t = opened(threads, &options("add, clear"));
        t.peer_leads(0);
        t.member(2, PEER);
        t.client(1);
        assert_eq!(t.send(1, &plain(7)), refused(PEER_0), "another leads");
        t.done();
    }
}

#[test]
fn t2_with_methods_an_own_write_is_judged_and_a_call_goes_up() {
    let led = || {
        let mut t = opened(Threads::One, &options("add"));
        t.client(1);
        t.gain(0, 1);
        t
    };
    let mut t = led();
    assert_eq!(t.hand(&[w(1, 0, 1).plain()]), 1);
    assert_eq!(t.proposed().len(), 1);
    let mut t = led();
    t.messages(1, &call(11, 0, 1));
    assert_eq!(t.sent(), []);
    assert!(items(&t.take(1 << 16)).iter().any(|i| i.0 == 2), "the call goes up");
}

#[test]
fn t2_with_no_names_a_client_s_plain_write_goes() {
    for none in [options(""), IN_GROUPS.to_vec()] {
        let mut t = opened(Threads::One, &none);
        t.client(1);
        t.gain(0, 1);
        assert_eq!(t.send(1, &[w(7, 0, 1).plain()]), []);
        assert_eq!(t.proposed().len(), 1);
    }
}

#[cfg(feature = "switch")]
#[test]
fn write_surface_14_off_bites() {
    bites("write-surface.14", "nodes::methods::t2_a_client_s_plain_write_or_mark_is_methods_only_where_it_is_received");
}

#[cfg(feature = "switch")]
#[test]
fn write_surface_15_off_bites() {
    bites("write-surface.15", "nodes::methods::t2_a_client_s_plain_write_or_mark_is_methods_only_where_it_is_received");
}
