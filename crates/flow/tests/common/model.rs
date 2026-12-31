//! A seeded run of the live link against a plain model: clients that hold
//! rows and cursors as client DESIGN 2.8 says, and a server's rows kept in a
//! map. It shares no code with `flow`. Run again with each link's frames
//! held until its client frees, as a credited link thread holds them, and
//! at a close only their `END`s read (spec/SURFACE.md 5.19 pick 2).

use flow::Took;
use wire::record::Body;

use super::rows::Seeds;
use super::*;

/// Each row by its key's list: its sequence and its value's bytes.
type Rows = BTreeMap<Vec<u8>, (u64, Vec<u8>)>;

/// A record as the model keeps it: its key's list and value, none for one
/// that changes no row, and its batch's writer time.
type Kept = (Option<(Vec<u8>, Vec<u8>)>, u64);

/// One group on the model's side.
#[derive(Default)]
struct Side {
    seqs: BTreeMap<u16, u64>,
    rows: Rows,
    log: BTreeMap<(u16, u64), Kept>,
    /// Each entry's records, by index; Raft's own holds none.
    entries: BTreeMap<u64, Vec<(u16, u64)>>,
    index: u64,
}

/// What a client asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Whole,
    Part(usize),
    Read(usize),
}

/// A client's selection: what it holds, and the number it is live under.
struct Sel {
    link: LinkId,
    group: GroupNo,
    kind: Kind,
    sub: u64,
    live: bool,
    /// Whether its last `SUB` was not taken, on a link past its cap.
    untaken: bool,
    cursor: BTreeMap<u16, u64>,
    /// A whole resource's place: the last entry it has had.
    at: Option<u64>,
    rows: Rows,
    time: Option<u64>,
    /// The parts of a picture not yet whole.
    parts: Vec<Msg>,
}

impl Sel {
    /// Whether a picture gave it a place.
    fn placed(&self) -> bool {
        self.at.is_some() || !self.cursor.is_empty()
    }
}

/// Node's hold of a picture: the rows as they stood, and where it stands.
struct Hold {
    at: (LinkId, u64),
    rows: Vec<(Vec<u8>, u64, Vec<u8>)>,
    next: usize,
    copies: u64,
}

struct World {
    l: Links,
    dials: Dials,
    keys: Vec<String>,
    sides: BTreeMap<GroupNo, Side>,
    sels: Vec<Sel>,
    holds: Vec<Hold>,
    owed: BTreeMap<LinkId, u64>,
    subs: u64,
    time: u64,
    cuts: u64,
    /// With credit, each link's frames not yet read, in order.
    waits: Option<BTreeMap<LinkId, Vec<Vec<u8>>>>,
    /// The messages a close dropped.
    dropped: u64,
}

impl World {
    fn new(dials: Dials, credit: bool) -> World {
        let keys: Vec<String> = (0..7).map(|i| format!("s{i}")).chain([twin("s0"), twin("s1")]).collect();
        let mut l = links_with(dials);
        let mut sides = BTreeMap::new();
        for g in [G, G2] {
            let seqs: BTreeMap<u16, u64> = keys.iter().map(|k| (slot(k), 0)).collect();
            load_in(&mut l, g, &seqs.iter().map(|(&s, &q)| (s, q)).collect::<Vec<_>>());
            sides.insert(g, Side { seqs, ..Side::default() });
        }
        let (sels, holds, owed) = (Vec::new(), Vec::new(), BTreeMap::new());
        let waits = credit.then(BTreeMap::new);
        World { l, dials, keys, sides, sels, holds, owed, subs: 0, time: T, cuts: 0, waits, dropped: 0 }
    }

    /// A frame the client reads: each message, or with `ends` its `END`s
    /// alone, the others dropped, as a link thread sends at a close.
    fn give(&mut self, link: LinkId, whole: &[u8], ends: bool) -> Result<(), String> {
        let f = wire::frame::read(whole, wire::frame::CAP).map_err(|e| format!("{e:?}"))?;
        for m in f.messages() {
            if ends && m.verb != END {
                self.dropped += 1;
                continue;
            }
            self.read(link, m.verb, m.flags, m.body)?;
        }
        Ok(())
    }

    /// The client reads every frame `link` holds for it: it frees, or it
    /// asks, which it does only once it has read what came.
    fn deliver(&mut self, link: LinkId) -> Result<(), String> {
        for f in self.waits.as_mut().and_then(|w| w.remove(&link)).unwrap_or_default() {
            self.give(link, &f, false)?;
        }
        Ok(())
    }

    /// One batch of sets, outcomes and bare marks, its writer time at times
    /// behind the one before, and at times Raft's own entry ahead of it.
    fn write(&mut self, r: &mut Seeds, g: GroupNo) -> Result<(), String> {
        let side = self.sides.get_mut(&g).expect("a side");
        self.time = if r.below(8) == 0 { self.time - r.below(50) } else { self.time + r.below(300) };
        let n = if r.below(12) == 0 { 20 } else { 1 + r.below(4) };
        let (mut recs, mut entry) = (Vec::new(), Vec::new());
        for _ in 0..n {
            let k = &self.keys[wire::num::ix64(r.below(9))];
            let q = side.seqs.entry(slot(k)).or_default();
            *q += 1;
            let what = r.below(8);
            let kept = match what {
                0 => {
                    recs.push(outcome(*q, k));
                    None
                }
                1 => {
                    recs.push(mark(*q, slot(k)));
                    None
                }
                _ => {
                    let v = i64::try_from(r.below(1 << 20)).unwrap_or(0);
                    recs.push(rec(*q, k, v));
                    side.rows.insert(key(k), (*q, int(v)));
                    Some((key(k), int(v)))
                }
            };
            side.log.insert((slot(k), *q), (kept, self.time));
            entry.push((slot(k), *q));
        }
        for h in &mut self.holds {
            let grew = r.below(3) * 40;
            if h.next < h.rows.len() && self.l.copies(h.at.0, h.at.1, h.copies + grew) {
                h.copies += grew;
            }
        }
        let b = batch(&recs, self.time);
        for b in if r.below(6) == 0 { vec![Vec::new(), b] } else { vec![b] } {
            side.index += 1;
            let fx = step(&mut self.l, Input::Applied { group: g, batch: &b, applied: side.index, checked: None });
            same("an apply's effects", &fx.list, &Vec::new())?;
        }
        side.entries.insert(side.index, entry);
        Ok(())
    }

    /// Asks for selection `n` again, from the place it holds.
    fn ask(&mut self, n: usize, again: bool) -> Result<(), String> {
        self.deliver(self.sels[n].link)?;
        let s = &mut self.sels[n];
        if !again {
            self.subs += 1;
            s.sub = self.subs;
        }
        s.live = true;
        s.untaken = false;
        s.time = None;
        s.parts.clear();
        let (selector, k) = match s.kind {
            Kind::Whole => (WHOLE, None),
            Kind::Part(k) => (PARTITION, Some(k)),
            Kind::Read(k) => (ONE_READ, Some(k)),
        };
        let mut cursor: Vec<(u16, u64)> = s.cursor.iter().map(|(&k, &q)| (k, q)).collect();
        cursor.retain(|_| k.is_some());
        let placed = s.placed();
        let a = SubArgs {
            group: s.group,
            sub: s.sub,
            selector,
            cursor: &cursor,
            at: s.at,
            key: k.map(|k| self.keys[k].as_str()),
            ..SubArgs::default()
        };
        let fx = sub_with(&mut self.l, s.link, a);
        let (at, group) = ((s.link, s.sub), s.group);
        self.holds.retain(|h| h.at != at);
        match kinds(&fx).as_slice() {
            // A link past its cap takes no `SUB`: its close tells the client.
            [] if self.cutting(at.0) => {
                self.sels[n].untaken = !self.l.has(at.0, at.1);
                Ok(())
            }
            [] => hold(placed && selector != ONE_READ, "a client with no place gets a picture"),
            ["picture"] => {
                let rows = self.sides[&group].rows.iter().map(|(k, (q, v))| (k.clone(), *q, v.clone())).collect();
                self.holds.push(Hold { at, rows, next: 0, copies: 0 });
                Ok(())
            }
            other => Err(format!("a SUB gave {other:?}")),
        }
    }

    /// Whether `link` is past its cap and not closed yet: a `SUB` with a
    /// number of its own is not taken.
    fn cutting(&mut self, link: LinkId) -> bool {
        sub(&mut self.l, link, 1 << 40, None);
        let took = self.l.has(link, 1 << 40);
        step(&mut self.l, Input::End { link, sub: 1 << 40 });
        !took
    }

    /// Walks each hold a few rows, or to its end.
    fn walk(&mut self, r: &mut Seeds, all: bool) {
        let l = &mut self.l;
        self.holds.retain_mut(|h| {
            let Some(mut p) = l.picture(h.at.0, h.at.1) else { return false };
            let mut left = if all { u64::MAX } else { r.below(6) };
            loop {
                if left == 0 {
                    p.pause();
                    return true;
                }
                left -= 1;
                let Some((k, q, v)) = h.rows.get(h.next) else {
                    p.copies(0);
                    p.end();
                    return false;
                };
                match p.row(k, Version::new(0, *q).unwrap(), v) {
                    Took::Row => h.next += 1,
                    Took::Wait => {
                        p.pause();
                        return true;
                    }
                    Took::Gone => return false,
                }
            }
        });
    }

    /// A seal, its frames read by each link's client.
    fn seal(&mut self) -> Result<(), String> {
        let fx = seal(&mut self.l);
        for e in &fx.list {
            match e {
                Effect::Frame { link, pieces } => {
                    let mut whole = Vec::new();
                    fx.whole_frame(*pieces, 1, &mut whole).map_err(|e| format!("{e:?}"))?;
                    *self.owed.entry(*link).or_default() += fx.frame_len(*pieces);
                    let f = wire::frame::read(&whole, wire::frame::CAP).map_err(|e| format!("{e:?}"))?;
                    let n = f.messages().count();
                    hold(n == 1 || fx.frame_len(*pieces) <= self.dials.frame_budget, "a frame past its budget")?;
                    match self.waits.as_mut() {
                        Some(w) => w.entry(*link).or_default().push(whole),
                        None => self.give(*link, &whole, false)?,
                    }
                }
                Effect::Close { link } => {
                    for f in self.waits.as_mut().and_then(|w| w.remove(link)).unwrap_or_default() {
                        self.give(*link, &f, true)?;
                    }
                    self.cuts += 1;
                    for s in self.sels.iter_mut().filter(|s| s.untaken && s.link == *link) {
                        s.live = false;
                    }
                    hold(!self.sels.iter().any(|s| s.live && s.link == *link), "a link closed with no END")?;
                    step(&mut self.l, Input::Down { link: *link });
                    self.owed.insert(*link, 0);
                }
                other => return Err(format!("a seal gave {other:?}")),
            }
        }
        for link in [L1, L2] {
            hold(self.l.waiting(link) <= self.dials.queue_cap, "a link held past its cap")?;
        }
        Ok(())
    }

    /// One message, as client DESIGN 2.8 reads it.
    fn read(&mut self, link: LinkId, verb: u8, flags: u8, body: &[u8]) -> Result<(), String> {
        let mut words = Keys::new();
        // A read whose picture a close dropped ends before it.
        let dropping = self.waits.is_some();
        if verb == DELTA {
            let d = wire::flow::delta(flags, body, &mut words).map_err(|e| format!("{e:?}"))?;
            let s = self.sels.iter_mut().find(|s| s.live && (s.link, s.sub) == (link, d.sub));
            let s = s.ok_or_else(|| format!("a DELTA for sub {}, not live", d.sub))?;
            hold(s.parts.is_empty(), "a DELTA inside a picture")?;
            hold(s.placed(), "a DELTA before a picture")?;
            let Side { log, entries, .. } = &self.sides[&s.group];
            same("whether a DELTA says its entries", d.whole, s.at.is_some())?;
            let listed: BTreeMap<u16, u64> = d.touched.map(|(k, v)| (k, v.seq())).collect();
            for run in d.runs {
                let (mut time, mut had) = (None, Vec::new());
                for x in run.records() {
                    let (k, at) = match x.body {
                        Body::Change { change, .. } => (Some(change.rows().bytes().to_vec()), change.slot(4095)),
                        Body::Outcome { row, .. } => (Some(row.bytes().to_vec()), row.slot(4095).unwrap_or(0)),
                        Body::Mark { slot, .. } => (None, slot),
                        Body::Skipped { .. } => return Err("a kind nobody wrote".into()),
                    };
                    let (kept, wrote) = log.get(&(at, x.seq)).ok_or("a record nobody wrote")?;
                    time = Some(*wrote);
                    let list = *listed.get(&at).ok_or("a record of a slot not listed")?;
                    had.push((at, x.seq));
                    let c = s.cursor.entry(at).or_default();
                    let take = match s.kind {
                        Kind::Whole => {
                            same("a whole's next record in its slot", x.seq, *c + 1)?;
                            true
                        }
                        Kind::Part(p) => {
                            same("a partition's record", k, Some(key(&self.keys[p])))?;
                            x.seq > *c && x.seq <= list
                        }
                        Kind::Read(_) => return Err("a DELTA for a one-time read".into()),
                    };
                    if take {
                        if s.kind == Kind::Whole {
                            *c = x.seq;
                        }
                        if let Some((k, v)) = kept {
                            hold(s.rows.get(k).is_none_or(|r| r.0 < x.seq), "a row goes back")?;
                            s.rows.insert(k.clone(), (x.seq, v.clone()));
                        }
                    }
                }
                if let Some(last) = s.at {
                    let index = run.index;
                    // Each entry whole, and none that holds a record left out.
                    let next = entries.range(last + 1..).next();
                    same("a whole's next entry", Some((&index, &had)), next)?;
                    s.at = Some(index);
                }
                // A reader's time never goes back (`subscribe.41`).
                let now = s.time.unwrap_or(0) + run.time_step;
                same("a run's time", Some(now), time.map(|t| t.max(s.time.unwrap_or(0))))?;
                s.time = Some(now);
            }
            for (at, q) in listed {
                let c = s.cursor.entry(at).or_default();
                hold(s.kind != Kind::Whole || *c >= q, "a slot behind its listed sequence")?;
                *c = (*c).max(q);
            }
            return Ok(());
        }
        let mut whole = vec![verb, flags];
        whole.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        whole.extend_from_slice(body);
        for m in decode(&whole)? {
            let sub = match &m {
                Msg::Snap { sub, .. } | Msg::End { sub, .. } | Msg::Delta { sub, .. } => *sub,
            };
            let s = self.sels.iter_mut().find(|s| s.live && (s.link, s.sub) == (link, sub));
            let s = s.ok_or_else(|| format!("{m:?}: not live"))?;
            match m {
                Msg::End { code, .. } => {
                    let read = matches!(s.kind, Kind::Read(_)) && code == wire::code::END;
                    hold(read || code == wire::flow::BACKPRESSURE, &format!("END {code}"))?;
                    s.live = false;
                    if read {
                        hold(s.placed() || dropping, "a read ended before its picture")?;
                        s.cursor.clear();
                    }
                }
                m => {
                    let last = matches!(m, Msg::Snap { last: true, .. });
                    if let Msg::Snap { last: true, at, .. } = m {
                        same("a whole picture's entry", at.is_some(), s.kind == Kind::Whole)?;
                        hold(at >= s.at, "a picture behind the place")?;
                        s.at = at;
                    }
                    s.parts.push(m);
                    if last {
                        let (rows, place) = joined(&core::mem::take(&mut s.parts), sub)?;
                        for (at, q) in place.ok_or("no place")? {
                            let c = s.cursor.entry(at).or_default();
                            hold(q >= *c, "a picture behind the cursor")?;
                            *c = q;
                        }
                        s.rows = rows.into_iter().map(|(k, q, v)| (k, (q, v))).collect();
                        // The picture's rows are the server's at its place.
                        let mut want = Rows::new();
                        for (&(at, q), (kept, _)) in &self.sides[&s.group].log {
                            if let Some((k, v)) = kept.as_ref().filter(|_| s.cursor.get(&at).is_some_and(|&c| q <= c)) {
                                want.insert(k.clone(), (q, v.clone()));
                            }
                        }
                        if let Kind::Part(p) | Kind::Read(p) = s.kind {
                            want.retain(|k, _| *k == key(&self.keys[p]));
                        }
                        same("a picture's rows", &s.rows, &want)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn sent(&mut self, link: LinkId, part: u64) -> Result<(), String> {
        self.deliver(link)?;
        let o = self.owed.entry(link).or_default();
        let bytes = *o * part / 4;
        *o -= bytes;
        step(&mut self.l, Input::Sent { link, bytes });
        Ok(())
    }

    /// At rest every live selection holds the server's rows.
    fn settle(&mut self, r: &mut Seeds) -> Result<(), String> {
        for _ in 0..3000 {
            self.walk(r, true);
            self.seal()?;
            let quiet = self.holds.is_empty() && self.owed.values().all(|&o| o == 0);
            for link in [L1, L2] {
                self.sent(link, 4)?;
            }
            if quiet {
                for s in self.sels.iter().filter(|s| s.live) {
                    let side = &self.sides[&s.group];
                    let mut want = side.rows.clone();
                    if let Kind::Part(p) = s.kind {
                        want.retain(|k, _| *k == key(&self.keys[p]));
                    }
                    same(&format!("rows of {:?}", s.kind), &s.rows, &want)?;
                    if s.kind == Kind::Whole {
                        let had = |c: &BTreeMap<u16, u64>| {
                            c.iter().filter(|c| *c.1 > 0).map(|(&s, &q)| (s, q)).collect::<Vec<_>>()
                        };
                        same("places", had(&s.cursor), had(&side.seqs))?;
                    }
                }
                return Ok(());
            }
        }
        Err("the links never came to rest".into())
    }
}

/// One seeded run: the links cut, and the messages their closes dropped.
fn run(r: &mut Seeds, dials: Dials, credit: bool) -> Result<(u64, u64), String> {
    let mut w = World::new(dials, credit);
    for turn in 0..260 {
        let g = if r.below(3) == 0 { G2 } else { G };
        match r.below(16) {
            0..=5 => w.write(r, g)?,
            6 | 7 if w.sels.len() < 9 => {
                let k = wire::num::ix64(r.below(9));
                let kind = [Kind::Whole, Kind::Part(k), Kind::Part(k), Kind::Read(k)][wire::num::ix64(r.below(4))];
                let link = if r.below(2) == 0 { L1 } else { L2 };
                w.sels.push(Sel {
                    link,
                    group: g,
                    kind,
                    sub: 0,
                    live: false,
                    untaken: false,
                    cursor: BTreeMap::new(),
                    at: None,
                    rows: Rows::new(),
                    time: None,
                    parts: Vec::new(),
                });
                w.ask(w.sels.len() - 1, false)?;
            }
            8 | 9 if !w.sels.is_empty() => {
                // One that ended asks again with what it holds; a live one
                // leaves, or asks again under its number.
                let n = wire::num::ix64(r.below(wire::num::len64(&w.sels)));
                let (live, link, sub) = (w.sels[n].live, w.sels[n].link, w.sels[n].sub);
                if !live {
                    w.ask(n, false)?;
                } else if r.below(2) == 0 {
                    w.deliver(link)?;
                    step(&mut w.l, Input::End { link, sub });
                    w.sels[n].live = false;
                } else {
                    w.ask(n, true)?;
                }
            }
            10 | 11 => w.walk(r, false),
            12 => w.walk(r, true),
            13 | 14 => {
                let part = r.below(5);
                w.sent(if r.below(2) == 0 { L1 } else { L2 }, part)?;
            }
            _ => {}
        }
        if r.below(3) > 0 {
            w.seal().map_err(|e| format!("turn {turn}: {e}"))?;
        }
    }
    w.settle(r)?;
    Ok((w.cuts, w.dropped))
}

/// `subscribe.3`, `subscribe.6`, `subscribe.31`: whatever joins, leaves,
/// asks again or falls behind while rows change, each picture is the
/// server's rows at its place, each `DELTA` goes on from the client's
/// cursor, and at rest every live selection's rows are the server's; one
/// that is cut is told so by an `END`.
pub fn seeded_clients_hold_the_servers_rows() -> Result<(), String> {
    let (cuts, _) = seeded(false)?;
    hold(cuts > 0, "no link was cut")
}

/// The same with credit (spec/SURFACE.md 5.19 pick 2): the frames a link
/// holds for its client at its close lose all but their `END`s, and each
/// client asks again from its cursor, or as a read whose picture never
/// came, and holds the server's rows all the same.
pub fn clients_that_lose_what_waits_at_a_close_hold_the_servers_rows() -> Result<(), String> {
    let (cuts, dropped) = seeded(true)?;
    hold(cuts > 0 && dropped > 0, &format!("{cuts} links cut, {dropped} messages dropped"))
}

/// 60 seeded runs: the links cut, and the messages their closes dropped.
fn seeded(credit: bool) -> Result<(u64, u64), String> {
    let (mut cuts, mut dropped) = (0, 0);
    for seed in 1..=60u64 {
        let mut r = Seeds(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let dials = Dials {
            ring_cap: 300 + r.below(6000),
            queue_cap: 700 + r.below(6000),
            part_cap: [8, 24, 64, 200, 1000][wire::num::ix64(r.below(5))],
            frame_budget: 60 + r.below(1500),
            past_cap: flow::PAST_CAP,
        };
        let (c, d) = run(&mut r, dials, credit).map_err(|e| format!("seed {seed}, {dials:?}: {e}"))?;
        cuts += c;
        dropped += d;
    }
    Ok((cuts, dropped))
}
