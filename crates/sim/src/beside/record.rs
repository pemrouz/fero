//! A record of the log as the plain model reads and writes it, through its
//! own codec for SHAPES's bytes (`lead_plain_shapes.rs`), which shares no code
//! with `wire`.

use alloc::vec::Vec;

use crate::lead::RESOURCE;
use crate::lead_plain_shapes::{self, Body, Head, Numbers, Outcome, Record, Step, Type};

use super::tree::{shapes_value, steps_out, tree_from, Tree};

/// The one group the runs use.
pub const GROUP: u16 = 1;

/// What a record says of its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A change of the row, or of a field at a path that is not empty: a
    /// value set, or with none a remove.
    Change { path: Vec<Vec<u8>>, value: Option<Tree> },
    /// A number with no change: a resend refused with this code.
    Refused(u8),
    /// The same, of a remove of nothing.
    Nothing,
    /// The same, of a call taken.
    Call,
}

/// One record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub seq: u64,
    pub numbers: Numbers,
    pub key: Vec<Vec<u8>>,
    pub what: What,
}

/// A SHAPES key's steps, which in the model are all text.
fn texts(steps: Vec<Step>) -> Vec<Vec<u8>> {
    let text = |s| match s {
        Step::Text(t) => t,
        Step::Number(_) => panic!("plain: a number step is not in the model"),
    };
    steps.into_iter().map(text).collect()
}

/// Reads one entry's data: its writer time and its records. It is checked
/// whole: its length, its CRC, its head and each record, strictly. The model
/// writes only what it has, so anything else is a failure of the run.
pub fn read(data: &[u8]) -> (u64, Vec<Item>) {
    let (head, records) =
        lead_plain_shapes::read_batch(data).unwrap_or_else(|why| panic!("plain: SHAPES refuses an entry: {why:?}"));
    (head.time, records.into_iter().map(item_from).collect())
}

fn item_from(r: Record) -> Item {
    assert!(r.more.is_empty() && !r.mark && r.tail.is_empty(), "plain: a record field not in the model");
    let numbers = r.numbers.expect("plain: a record kind not in the model");
    let (key, what) = match r.body {
        Body::Change(c) => {
            assert!(c.ty != Type::Insert && c.at.is_none(), "plain: an insert is not in the model");
            assert_eq!(c.ty == Type::Remove, c.value.is_none(), "plain: a value on a remove, or a set of none");
            (c.rows, What::Change { path: texts(c.path), value: c.value.map(tree_from) })
        }
        Body::Outcome(rows, o) => {
            let what = match o {
                Outcome::Refusal(code) => What::Refused(code),
                Outcome::Nothing => What::Nothing,
                Outcome::CallTaken => What::Call,
                Outcome::RoomNothing => panic!("plain: a room write is not in the model"),
            };
            (rows, what)
        }
        Body::Mark(_) | Body::Expiry(..) | Body::Skipped(_) => panic!("plain: a record kind not in the model"),
    };
    Item { seq: r.seq, numbers, key: texts(key), what }
}

fn record_of(it: &Item) -> Record {
    let rows = steps_out(&it.key);
    let body = match &it.what {
        What::Change { path, value } => {
            let ty = if value.is_none() { Type::Remove } else { Type::Update };
            let value = value.as_ref().map(shapes_value);
            Body::Change(lead_plain_shapes::Change { ty, rows, path: steps_out(path), at: None, value })
        }
        What::Refused(code) => Body::Outcome(rows, Outcome::Refusal(*code)),
        What::Nothing => Body::Outcome(rows, Outcome::Nothing),
        What::Call => Body::Outcome(rows, Outcome::CallTaken),
    };
    Record { seq: it.seq, more: Vec::new(), numbers: Some(it.numbers), mark: false, body, tail: Vec::new() }
}

/// Writes a batch (SHAPES 5.3): the head names the group, the term and the
/// offset of its first record.
pub fn write(term: u64, base: u64, time: u64, items: &[Item]) -> Vec<u8> {
    let head = Head { resource: RESOURCE, group: GROUP, term, base, time };
    let records: Vec<Record> = items.iter().map(record_of).collect();
    lead_plain_shapes::put_batch(&head, &records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip() {
        let key = alloc::vec![b"r".to_vec(), b"x".to_vec()];
        let value = Tree::Object(alloc::vec![(b"u".to_vec(), Tree::Text(b"t".to_vec()))]);
        let path = alloc::vec![b"f".to_vec()];
        let whats = [
            What::Change { path: path.clone(), value: Some(value) },
            What::Change { path, value: None },
            What::Refused(50),
            What::Nothing,
            What::Call,
        ];
        let numbers = Numbers { stream: 1 << 40, number: 2, floor: 1 };
        let items: Vec<Item> = whats.map(|what| Item { seq: 300, numbers, key: key.clone(), what }).into();
        assert_eq!(read(&write(2, 3, 7, &items)), (7, items));
    }
}
