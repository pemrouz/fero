//! A drawn world of openers (spec/HEAL.md 2.3, "As built in the kernel";
//! LAYERS 8.2's founding through the store): two to four servers open one
//! name, each with its own dir, one store on box 1 for them all. The first
//! server is on box 1; each other is there too, or, one time in four, told
//! that its settings name another box. Settings on box 1 name its own host
//! in its own letters or, half the time, in other letters and with IPv6
//! brackets; settings of another box name a loopback host and another
//! box's, half the time one whose address starts with box 1's. The world carries out what each
//! opener asks as `io`'s store thread and Node would: one ask at a time, in
//! the order asked, each answer stepped in later, out of order, or lost.
//! A server restarts at any step: a drawn number of the asks it made land
//! first, the rest and every answer are lost, and a new opener starts from
//! its dir and its journal. A found that lands then lands whole, or, one
//! time in two, only as far as the home group's copy, its leader's empty
//! entry flushed and its first entry not (`Held::Copy`). The directories list the servers that opened,
//! or, when the draw says so, nothing; a check of a listed address fails
//! one time in four before the calm. One run in ten draws a seed with
//! eleven rows of 100 KB in one slot, so one group's entry is past a
//! batch's room and the founding check (`found::check`), which each opener
//! is given at its open, refuses.
//!
//! What it holds, from the page's words and the model's properties
//! (`models/heal-founding`, `OneId` and `Adopt`): at most one first entry
//! lands, of the id the store holds; an opener whose dir held the id at its
//! start, or that is told another box, never writes a candidate, asks the
//! store or founds; once the world calms (answers come, directories list,
//! time passes) every opener holds the store's id in its dir and opens with
//! it, and one first entry has landed. Each first entry that lands is read
//! back as the page says, with each group's opening (`super::whole`). When
//! the check refuses, nothing is written or asked by any opener: the store
//! holds nothing, no first entry lands, and each opener on one box ends
//! refused.

use alloc::collections::VecDeque;

use kernel::found::{check, one_box, Bad, Dir, Held, In, Opener, Out, Step};

use super::{founding_by, row_of, slot_of_number, whole, Draw, Rows, A, B, C, D, OPTS};

/// One life of a server: its opener, what it asked and is not yet carried
/// out, and the answers on their way.
struct Life {
    o: Opener,
    asks: VecDeque<Out>,
    answers: Vec<In>,
    /// Whether its dir held the id at its start.
    held: bool,
}

/// One server: what lasts across its lives, and its life.
struct Server {
    peer: u64,
    /// Its settings' addresses, and its own.
    addresses: &'static [&'static str],
    own: &'static [&'static str],
    /// Whether its settings name another box.
    two: bool,
    dir: Dir,
    /// The candidate whose home group's first entry its journal holds.
    home: Option<[u8; 16]>,
    /// The candidate whose home group's copy its journal holds, made and
    /// led, perhaps with no first entry.
    copy: Option<[u8; 16]>,
    life: Life,
    /// The id it opened with in this life.
    opened: Option<[u8; 16]>,
    /// The founding check's answer for its founding.
    fits: Result<(), Bad>,
}

/// What a run found wrong, by what it breaks.
#[derive(Default, Debug)]
pub struct Found {
    /// More than one first entry, one of an id the store does not hold, or
    /// none at the end.
    pub ids: Vec<String>,
    /// An opener whose dir held the id that wrote, asked the store or
    /// founded.
    pub held: Vec<String>,
    /// An opener told another box that wrote, asked the store or founded.
    pub boxes: Vec<String>,
    /// An opener that did not end holding the store's id, or, when the
    /// check refuses, one on one box that did not end refused.
    pub ends: Vec<String>,
    /// An opener that wrote a candidate, asked the store or founded while
    /// its founding check had failed.
    pub unfit: Vec<String>,
    /// A first entry or an opening the page does not say.
    pub entries: Vec<String>,
    /// How often the runs reached each case worth reaching.
    pub reached: Reached,
}

/// The cases the runs must reach, counted.
#[derive(Default, Debug, Clone, Copy)]
pub struct Reached {
    /// An opener that kept an id the store held for another's candidate.
    pub adopted: u64,
    /// An opener across boxes that opened by a check.
    pub checked: u64,
    /// A life that started with the id in its dir.
    pub held: u64,
    /// A life that started with a candidate whose first entry had landed.
    pub founded: u64,
    /// A life that started with a candidate whose home group's copy the
    /// journal held with no first entry.
    pub copied: u64,
    /// A life that started with a candidate the store already held, not
    /// founded: a crash between the create and the flush.
    pub between: u64,
    /// An answer lost.
    pub lost: u64,
    /// An answer stepped in past an older one.
    pub late: u64,
    /// A directory's listing of nothing.
    pub unlisted: u64,
    /// A life on one box whose founding check refused its open.
    pub refused: u64,
    /// A life whose one-box check found another box, so it never founds.
    pub another: u64,
    /// A life on one box whose settings name its own host in other
    /// letters, or with brackets.
    pub cased: u64,
    /// A check's answer that every listed address failed.
    pub failed: u64,
}

/// Settings of one box: loopback, or this machine's own address.
const ONE: &[&str] = &["127.0.0.1:7001", "localhost:7002", "10.1.1.1:7003"];
const ONE_OWN: &[&str] = &["10.1.1.1"];
/// Settings of one box that name its own hosts in other letters, and an
/// IPv6 one in brackets.
const ONE_CASED: &[&str] = &["[::1]:7001", "BOX-A:7002", "[FE80::1]:7003"];
const ONE_CASED_OWN: &[&str] = &["box-a", "fe80::1", "10.1.1.1"];
/// Settings that name another box.
const TWO: &[&str] = &["127.0.0.1:7001", "10.2.2.2:7000"];
/// Settings that name another box whose address starts with this one's.
const TWO_NEAR: &[&str] = &["127.0.0.1:7001", "10.1.1.10:7000"];
const TWO_OWN: &[&str] = &["10.1.1.1"];

struct World {
    d: Draw,
    now: u64,
    store: Option<[u8; 16]>,
    servers: Vec<Server>,
    /// Each first entry that landed: the server and the id.
    landed: Vec<(u64, [u8; 16])>,
    lists: bool,
    groups: u16,
    seed: Rows,
    /// Whether answers may be lost: not once the world calms.
    lose: bool,
    found: Found,
}

impl World {
    fn new(run: u64) -> World {
        let mut d = Draw(run.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5eed);
        let n = 2 + d.below(3);
        let groups = [1, 2, 3, 4, 7, 16][usize::try_from(d.below(6)).unwrap()];
        let rows = d.below(24);
        let numbers: Vec<u64> = (0..rows).map(|_| d.below(1_000_000)).collect();
        let mut seed = Rows::of(&numbers);
        if d.one_in(10) {
            // Eleven rows of 100 KB in one slot: one group's entry is past
            // a batch's room.
            let n = d.below(1_000_000);
            for _ in 0..11 {
                let r = row_of(n, &[7; 100_000]);
                seed.bytes.extend_from_slice(&r);
                seed.rows.push((slot_of_number(n), r));
            }
        }
        let mut w = World {
            d,
            now: 1_000,
            store: None,
            servers: Vec::new(),
            landed: Vec::new(),
            lists: true,
            groups,
            seed,
            lose: true,
            found: Found::default(),
        };
        for (k, peer) in [A, B, C, D].into_iter().take(usize::try_from(n).unwrap()).enumerate() {
            let two = k > 0 && w.d.one_in(4);
            let (addresses, own) = match (two, w.d.one_in(2)) {
                (true, false) => (TWO, TWO_OWN),
                (true, true) => (TWO_NEAR, TWO_OWN),
                (false, false) => (ONE, ONE_OWN),
                (false, true) => (ONE_CASED, ONE_CASED_OWN),
            };
            let fits = check(&founding_by(peer, w.groups), &w.seed.seed());
            let life = w.life(Dir::Nothing, Held::Nothing, addresses, own, fits);
            w.servers.push(Server {
                peer,
                addresses,
                own,
                two,
                dir: Dir::Nothing,
                home: None,
                copy: None,
                life: life.0,
                opened: None,
                fits,
            });
            w.after(k, life.1);
        }
        w
    }

    /// A new life's opener, and its first output.
    fn life(&mut self, dir: Dir, home: Held, addresses: &[&str], own: &[&str], fits: Result<(), Bad>) -> (Life, Out) {
        let drawn = self.d.bytes();
        let one = one_box(addresses, own);
        let (o, out) = Opener::open(self.now, dir, home, one, fits, drawn, OPTS);
        let r = &mut self.found.reached;
        r.another += u64::from(!one);
        r.cased += u64::from(addresses == ONE_CASED);
        if matches!(out, Out::Refuse(_)) {
            r.refused += 1;
        }
        match dir {
            Dir::Id(_) => r.held += 1,
            Dir::Candidate(_) if home == Held::First => r.founded += 1,
            Dir::Candidate(_) if home == Held::Copy => r.copied += 1,
            Dir::Candidate(c) if self.store == Some(c) => r.between += 1,
            _ => {}
        }
        (Life { o, asks: VecDeque::new(), answers: Vec::new(), held: matches!(dir, Dir::Id(_)) }, out)
    }

    /// What server `k`'s opener gave: an ask queued, or its open.
    fn after(&mut self, k: usize, out: Out) {
        let s = &mut self.servers[k];
        let founds = matches!(out, Out::Write(_) | Out::Create(_) | Out::Found(_));
        if founds && s.life.held {
            self.found.held.push(format!("{:x} asked {out:?} with the id in its dir", s.peer));
        }
        if founds && s.two {
            self.found.boxes.push(format!("{:x} asked {out:?} across boxes", s.peer));
        }
        if founds && s.fits.is_err() {
            self.found.unfit.push(format!("{:x} asked {out:?} with its check failed", s.peer));
        }
        match out {
            Out::Nothing | Out::Refuse(_) => {}
            Out::Open(id) => {
                if s.two {
                    self.found.reached.checked += 1;
                }
                if s.dir != Dir::Id(id) {
                    self.found.ends.push(format!("{:x} opened with {id:?} while its dir held {:?}", s.peer, s.dir));
                }
                s.opened = Some(id);
            }
            _ => s.life.asks.push_back(out),
        }
    }

    /// Carries out server `k`'s oldest ask; its answer goes on its way
    /// unless `keep` is false or the draw loses it.
    fn carry(&mut self, k: usize, keep: bool) {
        let Some(ask) = self.servers[k].life.asks.pop_front() else { return };
        let answer = match ask {
            Out::Write(c) => {
                self.servers[k].dir = Dir::Candidate(c);
                In::Written(c)
            }
            Out::Create(c) => In::Stored(*self.store.get_or_insert(c)),
            Out::Found(c) => {
                let peer = self.servers[k].peer;
                if self.store != Some(c) {
                    self.found.ids.push(format!("{peer:x} founded {c:?}, the store holding {:?}", self.store));
                }
                self.servers[k].copy = Some(c);
                if !keep && self.d.one_in(2) {
                    // A crash after the copy was made and led, its empty
                    // entry flushed, before the first entry's flush.
                    return;
                }
                // A found asked twice would make a second first entry:
                // the second is counted as landed too, and breaks one id.
                self.landed.push((peer, c));
                if self.servers[k].home.is_none() {
                    let others: Vec<u64> = self.servers.iter().map(|s| s.peer).filter(|&p| p != peer).collect();
                    if let Err(e) = whole(peer, self.groups, &self.seed, &others) {
                        self.found.entries.push(format!("{peer:x}'s founding: {e}"));
                    }
                }
                self.servers[k].home = Some(c);
                // Node steps the flush in itself: it is never lost.
                self.servers[k].life.answers.push(In::Founded);
                return;
            }
            Out::Keep(id) => {
                if matches!(self.servers[k].dir, Dir::Candidate(c) if c != id) {
                    self.found.reached.adopted += 1;
                }
                self.servers[k].dir = Dir::Id(id);
                In::Kept(id)
            }
            Out::Lookup => {
                let n = if self.lists { self.servers.iter().filter(|s| s.opened.is_some()).count() } else { 0 };
                if n == 0 {
                    self.found.reached.unlisted += 1;
                }
                In::Listed(u32::try_from(n).unwrap())
            }
            // Every listed address fails its dial one time in four before
            // the calm, as when the holders' links are down.
            Out::Check if self.lose && self.d.one_in(4) => In::Failed,
            Out::Check => self.servers.iter().find_map(|s| s.opened).map_or(In::Failed, In::Checked),
            Out::Nothing | Out::Open(_) | Out::Refuse(_) => return,
        };
        if keep && self.lose && self.d.one_in(6) {
            self.found.reached.lost += 1;
        } else if keep {
            self.servers[k].life.answers.push(answer);
        }
    }

    /// Steps one of server `k`'s answers in: the `at`th on its way.
    fn answer(&mut self, k: usize, at: usize) {
        if at > 0 {
            self.found.reached.late += 1;
        }
        let input = self.servers[k].life.answers.remove(at);
        self.found.reached.failed += u64::from(input == In::Failed);
        let out = self.servers[k].life.o.step(self.now, input);
        self.after(k, out);
    }

    fn tick(&mut self, k: usize) {
        let out = self.servers[k].life.o.step(self.now, In::Tick);
        self.after(k, out);
    }

    /// Server `k` restarts: its first `landing` asks land, the rest and
    /// every answer are lost.
    fn restart(&mut self, k: usize, landing: usize) {
        for _ in 0..landing {
            self.carry(k, false);
        }
        let s = &self.servers[k];
        let home = match s.dir {
            Dir::Candidate(c) if s.home == Some(c) => Held::First,
            Dir::Candidate(c) if s.copy == Some(c) => Held::Copy,
            _ => Held::Nothing,
        };
        let (dir, addresses, own, fits) = (s.dir, s.addresses, s.own, s.fits);
        let (life, out) = self.life(dir, home, addresses, own, fits);
        self.servers[k].life = life;
        self.servers[k].opened = None;
        self.after(k, out);
    }

    /// One drawn step.
    fn step(&mut self) {
        let k = usize::try_from(self.d.below(u64::try_from(self.servers.len()).unwrap())).unwrap();
        match self.d.below(12) {
            0..=3 => self.carry(k, true),
            4..=6 => {
                let n = self.servers[k].life.answers.len();
                if n > 0 {
                    let at = usize::try_from(self.d.below(u64::try_from(n).unwrap())).unwrap();
                    self.answer(k, at);
                }
            }
            7..=8 => {
                self.now += self.d.below(1_500);
                self.tick(k);
            }
            9 => {
                let n = u64::try_from(self.servers[k].life.asks.len()).unwrap();
                let landing = usize::try_from(self.d.below(n + 1)).unwrap();
                self.restart(k, landing);
            }
            10 => self.lists = !self.d.one_in(3),
            _ => self.now += self.d.below(300),
        }
    }

    /// The calm: no answer lost, the directories list, every ask carried
    /// out and every answer stepped in, in order, and time passes, until
    /// every opener has opened or many rounds pass.
    fn calm(&mut self) {
        self.lose = false;
        self.lists = true;
        for _ in 0..200 {
            for k in 0..self.servers.len() {
                while !self.servers[k].life.asks.is_empty() {
                    self.carry(k, true);
                }
                while !self.servers[k].life.answers.is_empty() {
                    self.answer(k, 0);
                }
            }
            if self.servers.iter().all(|s| s.opened.is_some() || s.life.o.at() == Step::Refused) {
                return;
            }
            self.now += 5_000;
            for k in 0..self.servers.len() {
                self.tick(k);
            }
        }
    }

    /// What must hold at the end.
    fn end(&mut self) {
        if self.servers.iter().any(|s| s.fits.is_err()) {
            return self.end_refused();
        }
        let Some(id) = self.store else {
            self.found.ids.push("the store holds no id at the end".into());
            self.found.ends.push("no opener holds an id at the end".into());
            return;
        };
        if self.landed.len() != 1 || self.landed.iter().any(|&(_, c)| c != id) {
            self.found.ids.push(format!("first entries landed: {:?}, the store holding {id:?}", self.landed));
        }
        for s in &self.servers {
            if s.opened != Some(id) || s.dir != Dir::Id(id) {
                self.found
                    .ends
                    .push(format!("{:x} ends opened {:?}, its dir {:?}, the id {id:?}", s.peer, s.opened, s.dir));
            }
        }
    }
}

impl World {
    /// What must hold at the end of a run whose check refuses: nothing was
    /// stored or founded, and each opener on one box ended refused, with
    /// nothing in its dir.
    fn end_refused(&mut self) {
        if self.store.is_some() || !self.landed.is_empty() {
            self.found.unfit.push(format!("the check refused, the store holding {:?}", self.store));
        }
        for s in self.servers.iter().filter(|s| !s.two) {
            if s.life.o.at() != Step::Refused || s.dir != Dir::Nothing || s.fits.is_ok() {
                self.found.ends.push(format!("{:x} ends at {:?}, its dir {:?}, refused", s.peer, s.life.o.at(), s.dir));
            }
        }
    }
}

/// `runs` drawn runs of `steps` steps each, then the calm: what they found.
pub fn runs(runs: u64, steps: u64) -> Found {
    let mut all = Found::default();
    for run in 0..runs {
        let mut w = World::new(run);
        for _ in 0..steps {
            w.step();
        }
        w.calm();
        w.end();
        let tag = |v: Vec<String>| v.into_iter().map(move |e| format!("run {run}: {e}"));
        all.ids.extend(tag(w.found.ids));
        all.held.extend(tag(w.found.held));
        all.boxes.extend(tag(w.found.boxes));
        all.ends.extend(tag(w.found.ends));
        all.entries.extend(tag(w.found.entries));
        all.unfit.extend(tag(w.found.unfit));
        let (a, r) = (&mut all.reached, w.found.reached);
        a.adopted += r.adopted;
        a.checked += r.checked;
        a.held += r.held;
        a.founded += r.founded;
        a.copied += r.copied;
        a.between += r.between;
        a.lost += r.lost;
        a.late += r.late;
        a.unlisted += r.unlisted;
        a.refused += r.refused;
        a.another += r.another;
        a.cased += r.cased;
        a.failed += r.failed;
    }
    all
}

/// The runs every drawn row reads: 1,000 runs of 80 steps.
pub fn standard() -> Found {
    runs(1_000, 80)
}

/// `Err` with the first few of `found`, unless it is empty.
pub fn none(what: &str, found: &[String]) -> Result<(), String> {
    match found {
        [] => Ok(()),
        _ => Err(format!("{what}, {} times; first: {}", found.len(), found[..found.len().min(3)].join("; "))),
    }
}
