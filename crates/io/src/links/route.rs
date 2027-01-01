//! A link thread's routing under `group`: what the hub tells it, and each
//! frame it reads handed to the kernel threads its messages are for
//! (spec/SHELL.md 2.15).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::Thread;

use kernel::hub::{tagged, Routed, Router, FRONT};
use wire::ask::AskKind;
use wire::frame;
use wire::link::Role;
use wire::parts::Parts;
use wire::tape::{put_rising, Group, Hand};

use super::{Arrived, Conn, State, Ups, Worker};
use crate::fill::Filling;
use crate::link::Got;

/// What the hub tells each link thread under `group` (pick 7), each
/// answered on `back`, the hub's thread unparked after.
#[derive(Debug)]
pub enum Ctl {
    /// A kernel thread made: its inboxes and returns. The answer is each
    /// link up now, with its `HELLO`, and each member link's last `PING`
    /// frame, for the new thread's line queue before its open.
    Thread {
        /// Its number.
        thread: u64,
        /// Its inboxes and returns.
        ups: Ups,
    },
    /// A resource opened: the table's copy takes it.
    Open {
        /// Its number.
        number: u64,
        /// Its id.
        id: [u8; 16],
        /// Its name.
        name: String,
        /// Group 0's thread and group 1's.
        threads: [u64; 2],
    },
    /// A resource closed: out of the table's copy.
    Close {
        /// Its number.
        number: u64,
    },
    /// The server stops: the thread accepts, dials and reads nothing more.
    /// Answered, with nothing, once no link of it holds a part of a frame
    /// it cut ([`super::Links::quiet`]).
    Quiet,
}

/// A [`Ctl`] with where its answer goes.
#[derive(Debug)]
pub(super) struct Told {
    pub(super) ctl: Ctl,
    pub(super) back: Sender<Vec<Arrived>>,
    pub(super) hub: Thread,
}

/// Under `group`, a frame held at a `SUB` whose number is live at another
/// thread, until that thread's form 9 comes back.
#[derive(Debug)]
pub(super) struct Waiting {
    pub(super) frame: Vec<u8>,
    pub(super) parts: Parts,
    /// The place of the `SUB`.
    pub(super) at: usize,
    /// The sub's number.
    pub(super) sub: u64,
}

/// A link thread's routing under `group`.
#[derive(Debug)]
pub(super) struct Routing {
    pub(super) router: Router,
    /// Each kernel thread's inboxes and returns, by its number.
    pub(super) threads: BTreeMap<u64, Ups>,
    /// What the hub tells this thread.
    pub(super) told: Receiver<Told>,
}

impl Worker {
    /// A whole frame of `link` goes to the kernel thread, or the threads, it
    /// is for.
    pub(super) fn came(&mut self, link: u32, c: &mut Conn, frame: Vec<u8>, parts: Parts) {
        match self.routing {
            None => c.held.push_back((0, Arrived::Frame { link, frame, parts })),
            Some(_) => self.route(link, c, frame, parts, 0),
        }
    }

    /// The saver's word of saved rows goes up as a frame of `link`, or, with
    /// the link gone, back to it: the rows are for nothing then.
    pub(super) fn brought(&mut self, link: u32, group: Group, frame: Vec<u8>) {
        if let Some(mut c) = self.conns.remove(&link) {
            let read = (c.state == State::Open).then(|| c.inbound.frame(frame));
            let up = match read {
                Some(Ok(Got::Frame { frame, parts, .. })) => {
                    self.came(link, &mut c, frame, parts);
                    true
                }
                _ => false,
            };
            self.conns.insert(link, c);
            if up {
                return;
            }
        }
        if let Some(saver) = &self.saver {
            saver.fill(Filling::Drop(group));
        }
    }

    /// Under `group`, what the hub told this thread, each answered.
    pub(super) fn take_told(&mut self) {
        if self.counts.hold.load(Ordering::Acquire) {
            return;
        }
        let Some(r) = self.routing.as_mut() else { return };
        while let Ok(t) = r.told.try_recv() {
            if matches!(t.ctl, Ctl::Quiet) {
                self.quiet = true;
                self.quieted = Some(t);
                continue;
            }
            let mut answer = Vec::new();
            match t.ctl {
                Ctl::Thread { thread, ups } => {
                    for (&link, c) in &self.conns {
                        if !c.state.writes() {
                            continue;
                        }
                        if let Some(hello) = &c.hello {
                            answer.push(Arrived::Up { link, hello: hello.clone() });
                        }
                        if let Some(p) = &c.ping {
                            answer.push(p.clone());
                        }
                    }
                    r.threads.insert(thread, ups);
                }
                Ctl::Open { number, id, name, threads } => r.router.open(number, id, &name, threads),
                Ctl::Close { number } => r.router.close(number),
                Ctl::Quiet => {}
            }
            let _ = t.back.send(answer);
            t.hub.unpark();
        }
    }

    /// The stop's word answered, once every frame cut is handed out: no
    /// link holds an item, and none has a frame that waits at a `SUB`.
    pub(super) fn give_quiet(&mut self) {
        if self.quieted.is_none() || self.conns.values().any(|c| !c.held.is_empty() || c.waiting.is_some()) {
            return;
        }
        if let Some(t) = self.quieted.take() {
            let _ = t.back.send(Vec::new());
            t.hub.unpark();
        }
    }

    /// Kernel thread `t`'s inboxes and returns: the front's under `one`
    /// and for a thread this one does not know.
    pub(super) fn ups_of(&self, t: u64) -> &Ups {
        self.routing.as_ref().and_then(|r| r.threads.get(&t)).unwrap_or(&self.ups)
    }

    /// A link's down, on every kernel thread's inbox; out of the router.
    /// Under `group`, first the rest of a frame that waits at a `SUB`,
    /// though its hand-off is not back: nothing more goes out on the link,
    /// so no two subs of one number can be heard on it (spec/SHELL.md
    /// 2.15).
    pub(super) fn downs(&mut self, link: u32, c: &mut Conn) {
        while let Some(w) = c.waiting.take() {
            self.route(link, c, w.frame, w.parts, w.at);
        }
        if let Some(saver) = self.saver.as_ref().filter(|_| c.up == Some(Role::Member)) {
            saver.fill(Filling::Down { link });
        }
        match self.routing.as_mut() {
            None => c.held.push_back((0, Arrived::Down { link })),
            Some(r) => {
                r.router.down(link);
                for &t in r.threads.keys() {
                    c.held.push_back((t, Arrived::Down { link }));
                }
            }
        }
    }

    /// Under `group`, a frame read on `link` routed by the table's copy,
    /// its messages from place `from` on: whole to its one thread, or in
    /// part to each thread with its places (kind 25); a `PING` to every
    /// thread. At a `SUB` whose number is live at another thread, that
    /// thread is handed form 9 and the rest of the frame waits.
    pub(super) fn route(&mut self, link: u32, c: &mut Conn, frame: Vec<u8>, parts: Parts, from: usize) {
        let Some(r) = self.routing.as_mut() else { return };
        let mut to: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut pings = Vec::new();
        let mut again = None;
        for (i, p) in parts.messages.iter().enumerate().skip(from) {
            let place = u64::try_from(i).unwrap_or(u64::MAX);
            let body = parts.body(&frame, p);
            match r.router.route(link, p.verb, p.flags, body) {
                Routed::To(t) => {
                    let t = if r.threads.contains_key(&t) { t } else { FRONT };
                    if matches!(p.verb, frame::SUB | frame::END) {
                        super::credit::subbed(c, link, t, p.verb == frame::END);
                    }
                    to.entry(t).or_default().push(place);
                }
                Routed::Every => {
                    for &t in r.threads.keys() {
                        to.entry(t).or_default().push(place);
                    }
                    if p.verb == frame::PING {
                        pings.push(place);
                    }
                }
                Routed::Again { held, .. } => {
                    let sub = wire::flow::sub(p.flags, body).map_or(0, |s| s.sub);
                    again = Some((i, held, sub));
                    break;
                }
            }
        }
        let all = parts.messages.len();
        let whole = again.is_none() && from == 0 && to.len() == 1 && to.values().all(|v| v.len() == all);
        let keep = !pings.is_empty() && c.up == Some(Role::Member);
        if keep {
            // A copy only of a frame with a `PING`: one each `ping_ms` at
            // most on a member link.
            c.ping = Some(if pings.len() == all {
                Arrived::Frame { link, frame: frame.clone(), parts: parts.clone() }
            } else {
                let mut list = Vec::new();
                put_rising(&mut list, &pings);
                Arrived::Part { link, list, frame: Arc::from(frame.as_slice()), parts: parts.clone() }
            });
        }
        if whole {
            if let Some(&t) = to.keys().next() {
                c.held.push_back((t, Arrived::Frame { link, frame, parts }));
            }
            return;
        }
        let shared: Arc<[u8]> = Arc::from(frame.as_slice());
        // Each thread takes a copy of the parts, the last the parts
        // themselves, unless the frame waits at a `SUB` with them.
        let mut parts = Some(parts);
        let last = to.len();
        for (k, (t, places)) in to.into_iter().enumerate() {
            let copy = again.is_some() || k + 1 < last;
            let mine = if copy { parts.clone() } else { parts.take() }.unwrap_or_default();
            // A thread that takes every message of the frame takes it
            // whole, as kind 1 (SHAPES 10.4, kind 25): a `PING` alone, or
            // a `PING` beside asks all of its own group.
            if from == 0 && again.is_none() && places.len() == all {
                let whole = Arrived::Frame { link, frame: frame.clone(), parts: mine };
                c.held.push_back((t, whole));
                continue;
            }
            let mut list = Vec::new();
            put_rising(&mut list, &places);
            c.held.push_back((t, Arrived::Part { link, list, frame: Arc::clone(&shared), parts: mine }));
        }
        if let (Some((at, held, sub)), Some(parts)) = (again, parts) {
            let mut b = Vec::new();
            wire::tape::put_hand(&mut b, &Hand::Dropped { link, sub });
            c.held.push_back((held, Arrived::Hand(b)));
            c.waiting = Some(Waiting { frame, parts, at, sub });
        }
    }
}

/// `links.3`'s second site under `group` (pick 8), once a frame, as it is
/// read: whether each call's ask number rises, on a client link across
/// every thread, and on a member link for each of the peer's threads.
pub(super) fn calls_rise(c: &mut Conn, parts: &Parts) -> bool {
    let member = c.up == Some(Role::Member);
    for p in &parts.messages {
        if p.verb == frame::ASK && matches!(p.ask, Some((AskKind::Call, _))) {
            let peer = if member { tagged(p.number) } else { 0 };
            match c.last_call.iter_mut().find(|(t, _)| *t == peer) {
                Some((_, n)) if p.number <= *n => return false,
                Some((_, n)) => *n = p.number,
                None => c.last_call.push((peer, p.number)),
            }
        }
    }
    true
}
