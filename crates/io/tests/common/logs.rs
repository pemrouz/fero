//! A reader of a resource's log over a link of its own (spec/LOG.md), as a
//! test reads it: what each of its subs had.

use std::collections::BTreeMap;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread;

use wire::flow::{delta, end, snap};
use wire::frame::{self, CAP, DELTA, END, SNAP};
use wire::Keys;

use super::client::Frames;

/// A row a `SNAP` holds: its key's list, its sequence and its value.
pub type SnapRow = (Vec<u8>, u64, Vec<u8>);

/// What a reader link had, by sub: each `SNAP` as its rows and its place
/// in the lens's slot, each record's sequence in order, and each `END`'s
/// code.
#[derive(Clone, Debug, Default)]
pub struct Had {
    pub snaps: Vec<(Vec<SnapRow>, Option<u64>)>,
    pub seqs: Vec<u64>,
    pub ends: Vec<u8>,
}

/// Each sub's [`Had`] on a link, and why its reading stopped.
pub type Seen = Arc<Mutex<(BTreeMap<u64, Had>, Option<String>)>>;

/// Reads a link's frames on a thread of its own into `seen`, strictly:
/// a `SNAP` in parts, or with a cut row, is an error, as is a `DELTA`
/// before its sub's first `SNAP`.
pub fn read_link(mut sock: TcpStream, slot: u16, seen: Seen) {
    thread::spawn(move || {
        let (mut inb, mut keys) = (Frames::default(), Keys::new());
        let why = 'link: loop {
            while let Some(f) = inb.whole() {
                let Ok(read) = frame::read(&f, CAP) else { break 'link "a frame that does not read".to_string() };
                let mut s = seen.lock().unwrap();
                for m in read.messages() {
                    match m.verb {
                        SNAP => {
                            let Ok(p) = snap(m.flags, m.body, &mut keys) else { break 'link "a SNAP".into() };
                            if !(p.first && p.last) || p.cut || p.piece.is_some() {
                                break 'link format!("sub {}: a SNAP in parts", p.sub);
                            }
                            let rows = p.rows.map(|r| (r.key.bytes().to_vec(), r.version.seq(), r.value.to_vec()));
                            let at = p.place.and_then(|mut x| x.find(|x| x.0 == slot)).map(|x| x.1.seq());
                            s.0.entry(p.sub).or_default().snaps.push((rows.collect(), at));
                        }
                        DELTA => {
                            let Ok(d) = delta(m.flags, m.body, &mut keys) else { break 'link "a DELTA".into() };
                            let had = s.0.entry(d.sub).or_default();
                            if had.snaps.is_empty() {
                                break 'link format!("sub {}: a DELTA before its SNAP", d.sub);
                            }
                            had.seqs.extend(d.runs.flat_map(|r| r.records().map(|rec| rec.seq).collect::<Vec<_>>()));
                        }
                        END => {
                            let Ok(e) = end(m.flags, m.body) else { break 'link "an END".into() };
                            s.0.entry(e.sub).or_default().ends.push(e.code);
                        }
                        _ => {}
                    }
                }
            }
            match inb.more(&mut sock) {
                Ok(true) => {}
                Ok(false) => break "ended".into(),
                Err(e) => break e.to_string(),
            }
        };
        seen.lock().unwrap().1 = Some(why);
    });
}
