//! What stands where a tape file ends (SHAPES 10.4, kind 31), so that the
//! next one reads alone (spec/RECORDER.md 2.13): the clock, the links that
//! are up, the open resources, and how often the main thread crossed the
//! line. The tape writer keeps it from the events it writes, one a kernel
//! thread.

use std::collections::BTreeMap;

use wire::line::{call, item};
use wire::num::len64;
use wire::tape::{kind, put_event, put_stood, Event, Stood};
use wire::{Reader, Refused};

/// What one kernel thread's events so far leave standing.
#[derive(Debug, Default)]
pub(crate) struct Standing {
    trips: u64,
    /// The last tick's event, whole.
    tick: Vec<u8>,
    /// Each up link's event, whole.
    links: BTreeMap<u32, Vec<u8>>,
    /// Each open resource's: its open and the number it gave; then its
    /// opened item, once a take gave it.
    opens: BTreeMap<u64, (Vec<u8>, Vec<u8>)>,
    /// The last call's event, while what it gave may still come: the front
    /// may write other events between the two.
    last: Vec<u8>,
}

impl Standing {
    /// Takes in a buffer's events, and gives how many there were.
    pub(crate) fn pass(&mut self, b: &[u8]) -> u64 {
        let mut n = 0;
        for (k, body, whole) in events(b) {
            n += 1;
            // Node's own bytes: one that does not read leaves no mark here,
            // and a reader of the tape refuses it.
            let _ = match k {
                kind::TICK => {
                    whole.clone_into(&mut self.tick);
                    Ok(())
                }
                kind::LINK_UP | kind::LINK_DOWN => self.link(k == kind::LINK_UP, body, whole),
                kind::CALL => self.called(body, whole),
                kind::GAVE => self.gave(body, whole),
                _ => Ok(()),
            };
        }
        n
    }

    fn link(&mut self, up: bool, body: &[u8], whole: &[u8]) -> Result<(), Refused> {
        let link = Reader::new(body).u32()?;
        if up {
            self.links.insert(link, whole.to_vec());
        } else {
            self.links.remove(&link);
        }
        Ok(())
    }

    fn called(&mut self, body: &[u8], whole: &[u8]) -> Result<(), Refused> {
        let mut b = Reader::new(body);
        let of = b.u8()?;
        if call::said(of) { whole } else { &[] }.clone_into(&mut self.last);
        self.trips += u64::from(matches!(of, call::HAND_IN | call::TAKE));
        // Its first byte is 1 to open, and 2 to close.
        if of == call::OPEN && b.u8()? == 2 {
            self.opens.remove(&b.varint()?);
        }
        Ok(())
    }

    fn gave(&mut self, body: &[u8], whole: &[u8]) -> Result<(), Refused> {
        let mut b = Reader::new(body);
        let (of, gave) = (b.u8()?, b.varint()?);
        if of == call::OPEN {
            self.opens.insert(gave, ([&self.last, whole].concat(), Vec::new()));
        }
        self.last.clear();
        if of != call::TAKE || b.u8()? == 0 {
            return Ok(());
        }
        while !b.is_done() {
            let from = b;
            let (k, len) = (b.u8()?, b.u32()?);
            // An item whose head stands alone has bit 7 set, and no bytes.
            let bytes = if k < 1 << 7 { b.take(len.into())? } else { &[] };
            if k == item::OPENED {
                if let Some(r) = self.opens.get_mut(&Reader::new(bytes).varint()?) {
                    r.1 = b.since(from).to_vec();
                }
            }
        }
        Ok(())
    }

    /// Appends what stands, as a file that begins here has it.
    pub(crate) fn put(&self, out: &mut Vec<u8>) {
        let (mut events, mut items) = (self.tick.clone(), Vec::new());
        self.links.values().for_each(|l| events.extend_from_slice(l));
        for (open, opened) in self.opens.values() {
            events.extend_from_slice(open);
            items.extend_from_slice(opened);
        }
        if !items.is_empty() {
            put_event(&mut events, &Event::Called { call: call::TAKE, input: &[0], threads: &[0] });
            put_event(&mut events, &Event::Gave { call: call::TAKE, gave: len64(&items), bytes: Some(&items) });
        }
        events.extend_from_slice(&self.last);
        put_stood(out, &Stood { trips: self.trips, events: &events });
    }
}

/// Each whole event of `b`, walked by its kind and its length: its kind,
/// its body and all of it.
fn events(b: &[u8]) -> impl Iterator<Item = (u8, &[u8], &[u8])> {
    let mut r = Reader::new(b);
    std::iter::from_fn(move || {
        let from = r;
        let (k, len) = (r.u8().ok()?, r.varint().ok()?);
        let body = r.take(len).ok()?;
        Some((k, body, r.since(from)))
    })
}

/// How many whole events `b` holds.
#[must_use]
pub fn events_in(b: &[u8]) -> u64 {
    events(b).map(|_| 1).sum()
}
