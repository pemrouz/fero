//! The take made ahead (spec/ROWSTORE.md part 2, `row-store.3`): what a
//! thread's reads give between its gather and the hub's form 25.

use super::*;

/// A read between a take made ahead (form 12) and its form 25 answers as
/// of the take before, since the main thread has only its items; form 25
/// moves it to the take made ahead (spec/ROWSTORE.md part 2, row-store.3).
#[test]
fn a_read_before_form_25_is_as_of_the_take_before() {
    let (mut a, _) = two();
    a.gain(ORDERS, 0);
    a.client(LINK);
    let p = part(0);
    let read = |t: &mut T, row: &str| {
        let mut ops = Vec::new();
        wire::num::put_varint(&mut ops, 1);
        wire::change::put_steps(&mut ops, &[Step::Text(&p), Step::Text(row)]);
        let mut buf = vec![0; 1 << 12];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 1, operands: &ops, buf: &mut buf }));
        let mut at = vec![0; 64];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 4, operands: &[], buf: &mut at }));
        (buf[0] == 1, wire::Reader::new(&at[..usize::try_from(t.out.line).unwrap()]).varint().unwrap())
    };
    a.send(LINK, &write(1, ORDERS, &[&p, "r1"], 5, 1));
    a.commit(ORDERS, 0);
    a.gather();
    assert_eq!(read(&mut a, "r1"), (true, 1));
    a.send(LINK, &write(2, ORDERS, &[&p, "r2"], 5, 2));
    a.commit(ORDERS, 0);
    let (items, _) = a.ahead();
    assert_eq!(kinds(&items), [NOTICES], "the take made ahead gives r2's notice");
    assert_eq!(read(&mut a, "r2"), (false, 1), "before form 25: as of the take before");
    a.send(LINK, &write(3, ORDERS, &[&p, "r3"], 5, 3));
    a.commit(ORDERS, 0);
    assert_eq!(read(&mut a, "r3"), (false, 1), "a change after the take made ahead too");
    a.form(&Hand::Taken);
    assert_eq!((read(&mut a, "r2"), read(&mut a, "r3")), ((true, 2), (false, 2)), "form 25: as of the take made ahead");
    a.gather();
    assert_eq!(read(&mut a, "r3"), (true, 3));
    a.done();
}
