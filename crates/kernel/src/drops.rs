//! Removing a table (spec/DROP.md 2), the kernel's half. A drop is a few
//! lines in the table's own logs: the home log's first, from which the
//! home group takes no ask; one in each other group's log, which does the
//! same there, and one in the home log for it; then, once the store holds
//! the table's id as gone, the home log's last.
//!
//! - **A group's door** ([`Shut`]) closes at its line at the log end, where
//!   the judge stands, not at the apply: so a write answered `done` lies
//!   before the line, on a leader that won after the line was written too.
//! - **Node's half** ([`Drops`]) reads how far the drop has come from the
//!   home tables (`home.rs`), which every copy of every group keeps, and
//!   has whoever leads a group write that group's next line. Nothing of it
//!   is remembered but what was asked and when, so a leader that comes new
//!   goes on from the records.
//! - **The asks** wait at the server asked, whoever leads, until its own
//!   copy applied the last line.
//! - **Who comes later** ([`Look`]), to a server that closed the table, or
//!   started since: what names the id of a table not open here waits for the
//!   store's word, whether it was dropped. So nothing is kept of one.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::DONE;
use wire::code::{BAD_NAME, DROPPED, RETRY, WRONG_CLUSTER};
use wire::num::{ix, len64};
use wire::step::said;
use wire::system::{put_drop, put_record, Body, DropStep, System, SystemAsk};
use wire::Reader;

use crate::consensus::{Drive, ELECTION_TICK};
use crate::effect::{Answer, Effects};
use crate::group::Group;
use crate::input::Input;
use crate::live::group_no;
use crate::node::{Node, NodeOut, LOCAL};
use crate::opens::{records, StoreAsk, FREE, LOOK, MARK};

/// Whether a group takes no ask any more, by what it applied and at its
/// log end.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shut {
    applied: bool,
    end: bool,
}

impl Shut {
    /// The log end goes back to the applied state.
    pub(crate) fn reset_end(&mut self) {
        self.end = self.applied;
    }

    /// The system records `bytes`, back to back, are at the log end.
    pub(crate) fn at_end(&mut self, bytes: &[u8]) {
        self.end |= records(bytes)
            .any(|r| matches!(Reader::new(r).system_record(), Ok(System { body: Body::Drop(DropStep::Closed), .. })));
    }
}

impl Group {
    /// The group's line is applied: it takes no ask from here on.
    pub(crate) fn shut(&mut self) {
        self.shut = Shut { applied: true, end: true };
    }

    /// Whether it takes no ask at its log end.
    pub(crate) fn is_shut(&self) -> bool {
        self.shut.end
    }

    /// Ends each call running here, as a loss of the lead does.
    fn end_calls(&mut self, fx: &mut Effects) {
        fx.clear();
        #[cfg(feature = "tally")]
        {
            self.tally.unheard += u64::from(self.calls.fresh());
        }
        self.calls.lost(fx);
    }

    /// An input at a closed door: an ask, a call and a write the app's own
    /// check refused are judged by nothing and logged nowhere, and a step's
    /// question comes too late. Each is answered `dropped` once the line is
    /// applied, and `retry` before, since a line at the log end alone may
    /// still be lost with its leader, and the table lives on. Whether `i`
    /// was one.
    #[cold]
    #[inline(never)]
    pub(crate) fn refused(&mut self, i: &Input<'_>, fx: &mut Effects) -> bool {
        let code = if self.shut.applied { DROPPED } else { RETRY };
        let no = |reply, copy| Answer::plain(reply, copy, code);
        match i {
            Input::Asks(asks) => fx.answers.extend(asks.iter().map(|a| no(a.reply, a.parts.copy))),
            Input::Call(c) => fx.answers.push(no(c.reply, c.copy)),
            Input::Refuse(a, ..) => fx.answers.push(no(a.reply, a.parts.copy)),
            Input::Step(_) => {
                self.stood = false;
                fx.said.push(said::LATE);
            }
            _ => return false,
        }
        true
    }
}

/// The tables being dropped here, by number, and what waits for the store's
/// word on the id of one not open.
#[derive(Debug, Default)]
pub(crate) struct Drops {
    of: BTreeMap<u64, Under>,
    /// In the order asked, as the store answers them: one an id.
    looks: VecDeque<Look>,
    /// The tables whose drop the main thread is to hear of at the next
    /// gather.
    pub(crate) said: Vec<u64>,
    /// Each home copy that hears of no leader, and since when, or since it
    /// last asked whether its table is gone.
    unled: BTreeMap<u64, u64>,
}

/// An id the store was asked about, and what waits: its link, its number
/// there, and what it is. What came after that ask waits for the `next`,
/// since the id may have been marked in between.
#[derive(Debug)]
struct Look {
    id: [u8; 16],
    waits: Vec<(u32, u64, Late)>,
    next: Vec<(u32, u64, Late)>,
}

impl Look {
    fn keep(&mut self, mut waits: impl FnMut(&(u32, u64, Late)) -> bool) {
        self.waits.retain(&mut waits);
        self.next.retain(&mut waits);
    }
}

/// What names the id of a table not open here, or waits for the store's word
/// on one that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Late {
    /// An ask which table a drop by its name is of: the one open here.
    Name,
    /// An ask, or an open's or a link's check.
    Ask,
    /// An ask to drop it.
    Drop,
    /// A subscription, of this group.
    Sub(u16),
}

/// One table's drop.
#[derive(Debug, Default)]
struct Under {
    /// Each ask that waits for the last line: its link and ask number.
    asks: Vec<(u32, u64)>,
    /// When each step may be asked for again, by its place in [`Line`].
    again: [u64; 4],
    /// Whether the store was asked to mark the id, and whether it did.
    marking: bool,
    marked: bool,
    /// Whether a line of the drop is applied here: no ask is taken.
    shut: bool,
    /// Whether the table is gone, and when the main thread may hear of it.
    gone: bool,
    ends: Option<u64>,
}

/// The steps a server asks for, each again after a while.
#[derive(Clone, Copy, Debug)]
enum Line {
    Asked,
    Closed,
    Told,
    Gone,
}

impl Under {
    /// Whether `line` may be asked for at `now`; then not again before
    /// `wait`.
    fn due(&mut self, line: Line, now: u64, wait: u64) -> bool {
        let at = &mut self.again[ix(line as u32)];
        let due = now >= *at;
        if due {
            *at = now.saturating_add(wait);
        }
        due
    }
}

impl Drops {
    /// Whether the table numbered `number` takes no ask here.
    pub(crate) fn shut(&self, number: Option<u64>) -> bool {
        number.and_then(|n| self.of.get(&n)).is_some_and(|u| u.shut)
    }

    /// A home copy of the table numbered `number` hears of a leader, or of
    /// none, at `now`.
    pub(crate) fn led(&mut self, number: u64, led: bool, now: u64) {
        if led {
            self.unled.remove(&number);
        } else {
            self.unled.entry(number).or_insert(now);
        }
    }

    /// Link `link` is down: its asks wait no more.
    pub(crate) fn left(&mut self, link: u32) {
        self.of.values_mut().for_each(|u| u.asks.retain(|a| a.0 != link));
        self.looks.iter_mut().for_each(|l| l.keep(|w| w.0 != link));
    }

    /// Sub `sub` on `link` ended: it waits no more.
    pub(crate) fn sub_ended(&mut self, link: u32, sub: u64) {
        let it = |w: &(u32, u64, Late)| (w.0, w.1) == (link, sub) && matches!(w.2, Late::Sub(_));
        self.looks.iter_mut().for_each(|l| l.keep(|w| !it(w)));
    }

    /// A line of the drop of the table numbered `number` is in its home
    /// tables here.
    pub(crate) fn seen(&mut self, number: u64) {
        self.of.entry(number).or_default();
    }
}

/// The ask of the store whether the id of the table numbered `number`, or 0
/// for one not open here, is marked.
fn look(number: u64, name: &str, id: [u8; 16]) -> StoreAsk {
    StoreAsk { resource: number, form: LOOK, name: String::from(name), id, group: None }
}

/// The system record of `step`, as a log holds it.
fn line(step: DropStep) -> Vec<u8> {
    let (mut body, mut out) = (Vec::new(), Vec::new());
    put_drop(&mut body, step);
    put_record(&mut out, &body, &[]);
    out
}

impl Node {
    /// A client's or the line's ask `a` to drop a table, on `link`. By its
    /// name, it is told the id of the one open here, once the store says
    /// that it is not one dropped before. By its id, it waits here until the
    /// table is gone; one of a table not open is told to ask again, by its
    /// name, or that it is gone. One of fero's own is refused.
    pub(crate) fn drop_asked(&mut self, link: u32, a: &SystemAsk<'_>, out: &mut NodeOut) {
        let (ask, named) = (a.ask, a.check.is_some());
        let Some(number) = self.found(a.check, &a.resource) else {
            self.not_open((link, ask, Late::Drop), a.check, &a.resource, out);
            return;
        };
        let r = &self.resources[&number];
        if r.name.starts_with('#') {
            self.answer_code(link, ask, BAD_NAME, None, out);
            return;
        }
        let id = r.id;
        if self.lost_says(number, (link, ask), named || link & LOCAL != 0, named, out) {
            return;
        }
        if named {
            self.late(&id, (link, ask, Late::Name), out);
            return;
        }
        self.drops.of.entry(number).or_default().asks.push((link, ask));
    }

    /// `what` waits for the store to say whether the table `id` was dropped:
    /// asked once for all of one step, and once more for all that come
    /// before its word.
    #[cold]
    pub(crate) fn late(&mut self, id: &[u8; 16], what: (u32, u64, Late), out: &mut NodeOut) {
        if let Some(l) = self.drops.looks.iter_mut().find(|l| l.id == *id) {
            let asked = out.stores.iter().any(|s| (s.resource, s.form) == (0, LOOK) && s.id == *id);
            (if asked { &mut l.waits } else { &mut l.next }).push(what);
            return;
        }
        self.look_up(*id, alloc::vec![what], out);
    }

    fn look_up(&mut self, id: [u8; 16], waits: Vec<(u32, u64, Late)>, out: &mut NodeOut) {
        self.drops.looks.push_back(Look { id, waits, next: Vec::new() });
        out.stores.push(look(0, "", id));
    }

    /// The store's word on the id asked about longest ago, `gone` when it is
    /// that one. One that was not dropped is of another cluster, or closed by
    /// this server's app.
    fn looked(&mut self, gone: [u8; 16], out: &mut NodeOut) {
        let Some(l) = self.drops.looks.pop_front() else { return };
        let gone = l.id == gone;
        let open = self.ids.get(&l.id).copied();
        // One dropped before, and open here still, goes now.
        if let Some(number) = open.filter(|_| gone) {
            self.drops.of.entry(number).or_default().gone = true;
        }
        if !l.next.is_empty() {
            self.look_up(l.id, l.next, out);
        }
        for (link, n, what) in l.waits {
            let code = match what {
                Late::Drop if gone => DONE,
                Late::Name if open.is_some() && !gone => DONE,
                Late::Name => RETRY,
                _ if gone => DROPPED,
                Late::Ask => WRONG_CLUSTER,
                Late::Drop | Late::Sub(_) => RETRY,
            };
            match what {
                Late::Name => self.answer_code(link, n, code, open.filter(|_| code == DONE), out),
                Late::Ask | Late::Drop => self.answer_code(link, n, code, None, out),
                Late::Sub(group) => self.sub_over((link, n), group_no(0, group), code, None),
            }
        }
    }

    /// The store's answer to an ask of this file: the id of the table
    /// numbered `number` is marked; for a look, only when `id` is it.
    /// Number 0 is for what waits ([`Node::late`]).
    pub(crate) fn drop_stored(&mut self, number: u64, form: u8, id: [u8; 16], out: &mut NodeOut) {
        if number == 0 {
            return self.looked(id, out);
        }
        if self.resources.get(&number).is_none_or(|r| r.id != id) {
            return;
        }
        let u = self.drops.of.entry(number).or_default();
        u.marked = true;
        u.gone |= form == LOOK;
    }

    /// At a tick: a home copy that heard of no leader for the wait before a
    /// step is asked for again asks whether its table is gone, and again
    /// after as long. The others may have dropped it while this one was
    /// away, and a group that closed tells no one any more.
    pub(crate) fn drop_looks(&mut self, out: &mut NodeOut) {
        let wait = self.grow.again_ms();
        for (number, at) in &mut self.drops.unled {
            if self.now < at.saturating_add(wait) {
                continue;
            }
            *at = self.now;
            if let Some(r) = self.resources.get(number) {
                out.stores.push(look(*number, &r.name, r.id));
            }
        }
    }

    /// Takes each drop a step further where this server leads. Whether a
    /// seal or the drive must take something.
    pub(crate) fn drops_step(&mut self, d: &Drive, out: &mut NodeOut) -> bool {
        if self.drops.of.is_empty() {
            return false;
        }
        let under: Vec<u64> = self.drops.of.keys().copied().collect();
        let mut gave = false;
        for number in under {
            gave |= self.drop_step(number, d, out);
        }
        gave
    }

    fn drop_step(&mut self, number: u64, d: &Drive, out: &mut NodeOut) -> bool {
        let (now, wait) = (self.now, self.grow.again_ms());
        let r = &self.resources[&number];
        let id = r.id;
        let u = self.drops.of.get_mut(&number).expect("kernel: a drop under way is in its list");
        let homes = r.homes.as_deref();
        let at = homes.and_then(|h| h.home.dropping());
        u.gone |= at.is_some_and(|at| at.gone);
        if u.gone {
            self.dropped(number, d, out);
            return false;
        }
        // Each group led here, with its number.
        let led = || (0u16..).zip(&r.groups).filter_map(|(g, h)| Some((g, h.as_ref().filter(|h| h.term.is_some())?)));
        let home = led().next().filter(|h| h.0 == 0).map(|h| &h.1.g);
        let Some(at) = at else {
            // The first line, for the asks that wait: from the home's
            // leader, whoever that is, unless it is at the log end here.
            let asks = !u.asks.is_empty() && home.is_none_or(|g| !g.is_shut());
            let due = asks && u.due(Line::Asked, now, wait);
            if due {
                self.home_ask(number, &line(DropStep::Closed), out);
            }
            return due;
        };
        // What waits to be asked for: of each other group led here, its own
        // line, and once that is applied, the home's word of it.
        let (mut own, mut told) = (Vec::new(), Vec::new());
        for (group, h) in led().filter(|h| h.0 != 0) {
            if rule!("resource-drop.1", !h.g.is_shut(), off = false) {
                if u.due(Line::Closed, now, wait) {
                    own.push(group);
                }
            } else if !at.told.contains(&group)
                && homes.is_some_and(|h| h.own[ix(u32::from(group))].closed())
                && u.due(Line::Told, now, wait)
            {
                told.push(group);
            }
        }
        // `resource-drop.2`: the mark once every other group has closed,
        // then the last line. Off, at once.
        let all = rule!("resource-drop.2", len64(&at.told) + 1 == len64(&r.groups), off = true);
        let all = all && home.is_some();
        if all && !u.marking {
            u.marking = true;
            out.stores.push(StoreAsk { resource: number, form: MARK, name: r.name.clone(), id, group: None });
        }
        let last = all && u.marked && u.due(Line::Gone, now, wait);
        let first = !core::mem::replace(&mut u.shut, true);
        if first {
            self.drop_shut(number, d, out);
        }
        let mut gave = false;
        for group in own {
            gave |= self.put_records((id, group), &line(DropStep::Closed), false);
        }
        for group in told {
            self.home_ask(number, &line(DropStep::Told(group)), out);
            gave = true;
        }
        if last {
            gave |= self.put_records((id, 0), &line(DropStep::Gone), false);
        }
        gave
    }

    /// The first line of a drop is applied here: each client's reader of
    /// the table hears of it, and each call running here is answered
    /// `unknown`, since no step of it will stand.
    fn drop_shut(&mut self, number: u64, d: &Drive, out: &mut NodeOut) {
        self.subs_over(number, DROPPED, None, out);
        for group in 0..2 {
            let r = self.resources.get_mut(&number).expect(crate::node::IN);
            let Some(h) = r.groups[ix(u32::from(group))].as_mut() else { continue };
            h.g.end_calls(&mut self.fx);
            self.answers(number, group, Some(d), out);
        }
        self.roots_unknown(number, out);
    }

    /// The table numbered `number` is gone: the asks that waited are
    /// answered, and the main thread hears of it once, from the home
    /// group's Node. A leader with other copies says so one election
    /// timeout later, so that they hear of the last line from it.
    fn dropped(&mut self, number: u64, d: &Drive, out: &mut NodeOut) {
        let r = &self.resources[&number];
        let (id, home) = (r.id, r.holds(0));
        let first = !core::mem::replace(&mut self.under(number).shut, true);
        if first {
            self.drop_shut(number, d, out);
        }
        for (link, ask) in core::mem::take(&mut self.under(number).asks) {
            self.answer_code(link, ask, DONE, None, out);
        }
        if !home {
            return;
        }
        let others = d.config((id, 0)).is_some_and(|c| len64(&c.voters) + len64(&c.learners) > 1);
        let leads = self.resources[&number].groups[0].as_ref().is_some_and(|h| h.term.is_some());
        let wait = if leads && others { self.grow.tick_ms().saturating_mul(ELECTION_TICK) } else { 0 };
        let now = self.now;
        let u = self.under(number);
        if now >= *u.ends.get_or_insert(now.saturating_add(wait)) {
            u.ends = Some(u64::MAX);
            self.drops.said.push(number);
        }
    }

    fn under(&mut self, number: u64) -> &mut Under {
        self.drops.of.get_mut(&number).expect("kernel: a drop under way is in its list")
    }

    /// The table numbered `number`, `name`, closes here: an ask that waits
    /// is sent on to ask again, and a table that is gone is forgotten and
    /// its files freed, by the home group's Node.
    pub(crate) fn drop_closed(&mut self, number: u64, (name, id, home): (&str, [u8; 16], bool), out: &mut NodeOut) {
        self.drops.unled.remove(&number);
        let Some(u) = self.drops.of.remove(&number) else { return };
        for (link, ask) in u.asks {
            self.answer_code(link, ask, RETRY, None, out);
        }
        if u.gone {
            self.opens.forget(name);
            if home {
                out.stores.push(StoreAsk { resource: number, form: FREE, name: name.into(), id, group: None });
            }
        }
    }
}
