//! What a world holds back on its way to a client (spec/WORLD.md 9,
//! `world.3`): one group's changes on one link are a lane, which keeps its
//! order, and two lanes come in an order the world's seed draws.
//!
//! It stands where the network does. Node is told that a frame was taken
//! whole; what of it a lane holds is on its way.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use wire::flow::{self, ONE_READ};
use wire::frame::{self, Message, CAP, DELTA, END, SNAP, SUB, VERSION};
use wire::num::{len64, Reader};

/// One group's changes on one link: the link, the resource and the group.
type Lane = (u32, [u8; 16], u16);

/// The lanes of a server's links, and what each holds.
#[derive(Debug, Default)]
pub struct Shuffle {
    /// The draws' state; none where nothing is ever held.
    draws: Option<u64>,
    /// The lane of each subscription, by its link and its number.
    subs: BTreeMap<(u32, u64), Lane>,
    /// What each lane holds, message by message; a lane that holds nothing
    /// is not here.
    held: BTreeMap<Lane, VecDeque<Vec<u8>>>,
}

impl Shuffle {
    /// Holds back from now on, by draws from `seed`.
    pub fn on(&mut self, seed: u64) {
        self.draws = Some(seed);
    }

    /// Whether it holds back at all.
    pub const fn is_on(&self) -> bool {
        self.draws.is_some()
    }

    /// Every link went.
    pub fn clear(&mut self) {
        self.subs.clear();
        self.held.clear();
    }

    /// Link `link` went, and what it was still to bring with it.
    pub fn gone(&mut self, link: u32) {
        self.subs.retain(|(l, _), _| *l != link);
        self.held.retain(|(l, ..), _| *l != link);
    }

    /// Learns the subscriptions a client's frame asks for. A one-time read
    /// has no lane: its answer is held no more than a write's is.
    pub fn asked(&mut self, link: u32, bytes: &[u8]) {
        if !self.is_on() {
            return;
        }
        for m in frame::messages(bytes).filter(|m| m.verb == SUB) {
            let s = flow::sub(m.flags, m.body).expect("solo: a SUB reads");
            if s.selector != ONE_READ {
                self.subs.insert((link, s.sub), (link, s.resource, s.group));
            }
        }
    }

    /// The lane a message to `link` goes by, if any.
    fn lane(&self, link: u32, m: &Message<'_>) -> Option<Lane> {
        let sub = matches!(m.verb, SNAP | DELTA | END).then(|| Reader::new(m.body).varint().ok())??;
        self.subs.get(&(link, sub)).copied()
    }

    /// What of a frame to `link` goes on now: the frame itself, a shorter
    /// one where a lane holds some of it back, or no byte where none goes. A
    /// lane that holds something holds what comes behind it too; an empty
    /// one draws. A picture is never held, and takes along what its lane
    /// holds: come after the answer to a write it is behind, it would be
    /// asked for again a moment later, and here no time passes.
    pub fn part(&mut self, link: u32, bytes: Vec<u8>) -> Vec<u8> {
        if !self.is_on() {
            return bytes;
        }
        let (mut on, mut open, mut whole) = (Vec::new(), BTreeSet::new(), true);
        frame::begin(&mut on);
        let bare = on.len();
        for m in frame::messages(&bytes) {
            let mut lane = self.lane(link, &m).filter(|lane| !open.contains(lane));
            if m.verb == SNAP {
                for held in lane.and_then(|lane| self.held.remove(&lane)).unwrap_or_default() {
                    on.extend(held);
                    whole = false;
                }
                open.extend(lane.take());
            }
            match lane {
                Some(lane) if self.held.contains_key(&lane) || self.draw(2) == 0 => {
                    let mut kept = Vec::new();
                    put(&mut kept, &m);
                    self.held.entry(lane).or_default().push_back(kept);
                    whole = false;
                }
                _ => {
                    open.extend(lane);
                    put(&mut on, &m);
                }
            }
        }
        if whole {
            return bytes;
        }
        if on.len() == bare {
            return Vec::new();
        }
        sealed(on)
    }

    /// Lets one lane go, drawn among those that hold something: its link and
    /// a frame of what it held, as much of it as a frame may have.
    pub fn loosen(&mut self) -> Option<(u32, Vec<u8>)> {
        let most = u64::try_from(self.held.len()).ok().filter(|n| *n > 0)?;
        let at = self.draw(most);
        let ((&lane, held), _) = self.held.iter_mut().zip(0..).find(|(_, n)| *n == at)?;
        let mut out = Vec::new();
        frame::begin(&mut out);
        let bare = out.len();
        while let Some(m) = held.front().filter(|m| out.len() == bare || len64(&out) + len64(m) <= u64::from(CAP)) {
            out.extend_from_slice(m);
            held.pop_front();
        }
        if held.is_empty() {
            self.held.remove(&lane);
        }
        Some((lane.0, sealed(out)))
    }

    /// A draw below `of`: splitmix64's next, whose high bits are its best.
    fn draw(&mut self, of: u64) -> u64 {
        let state = self.draws.get_or_insert(0);
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 32) % of
    }
}

fn put(out: &mut Vec<u8>, m: &Message<'_>) {
    let at = frame::begin_message(out, m.verb, m.flags);
    out.extend_from_slice(m.body);
    frame::end_message(out, at, 0).expect("solo: a message as long as it was");
}

fn sealed(mut frame: Vec<u8>) -> Vec<u8> {
    frame::seal(&mut frame, VERSION, &[]).expect("solo: a frame of whole messages");
    frame
}
