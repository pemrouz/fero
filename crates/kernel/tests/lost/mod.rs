//! A table lost to another server start (spec/DISK.md 2.6), its groups on
//! threads of their own: what `tests/nodes/lost.rs` cannot show on one Node.

use kernel::opens::{KEEP, WRITE};

use super::*;

/// Founded here and lost before the store said its id is kept (spec/DISK.md
/// 2.6), its first entry applied or not yet, then held again with the id
/// another server start kept: the open waited for that word alone, so the
/// home thread's next gather gives kind 10, and the restore is asked.
#[test]
fn an_open_founded_here_and_kept_by_another_start_is_answered_once_held_again() {
    let key = (id(ORDERS), 0);
    for applied in [true, false] {
        let (mut home, mut other) = (T::new(1), two().1);
        let open =
            Hand::Open { resource: ORDERS_NO, group: 0, id: id(ORDERS), founds: true, name: ORDERS, options: &[8, 0] };
        home.form(&open);
        let (p, term) = (home.peers.helper(), home.view(key).term);
        let (from, me) = (home.peers.id(p), home.peers.me_id());
        home.by_peer(p, &peers::timeout_now(key, from, me, term));
        home.durable();
        home.by_peer(p, &peers::voted(key, from, me, term + 1));
        home.durable();
        home.ack_to(ORDERS, 0, if applied { 2 } else { 1 });
        let kept: Vec<u8> = home.out.stores.iter().map(|a| a.form).collect();
        assert_eq!(kept, if applied { vec![KEEP] } else { vec![] }, "its first entry applied asks to keep");
        other.gain(ORDERS, 1);
        other.gather();
        for (_, body) in other.handed() {
            home.hand(&body);
        }
        home.form(&Hand::Holder { resource: ORDERS_NO, address: "10.0.0.2:4000" });
        home.form(&open);
        assert_eq!(home.out.stores[0].form, WRITE, "asked for again");
        assert!(!kinds(&home.gather().0).contains(&OPENED), "the open waits for the id kept");
        home.step(NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) });
        assert_eq!(home.out.restores.len(), 1, "held again, its log is read");
        assert!(kinds(&home.gather().0).contains(&OPENED));
    }
}
