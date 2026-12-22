//! `drive`: the comparison's own client (FRAME.md, "How a reading is
//! taken"): one thread that writes to any number of resources, each write
//! due at a moment set before the run, so a slow server cannot hide its own
//! waits.
//!
//! `drive --hosts <a,b,..> --flow <spec>... [--fill] [--warm <s>] [--secs
//! <s>] [--patience <ms>] [--drain <s>]`. A flow's spec is
//! `name=<prefix>,from=<k>,n=<count>,rate=<a second each, 0 for flat out>,
//! window=<in flight at most>,rows=<n>,bytes=<n>,link=<own|shared>`: `n`
//! resources `<prefix><from>` and up, each written over `rows` partitions,
//! its two groups in turn. A paced write's delay runs from its due moment, a
//! flat out one's from its send, to its answer. `--fill` writes each row
//! once first, flat out. `--patience` moves a resource to the next server
//! when its oldest write has waited that long. `--answered <file>` gives each
//! write a value of its own and writes down each one answered, for `kept`;
//! never in a timed run.
//!
//! It prints `filled <ns>`, `window start`, `window end`, then a line a
//! resource, `flow <name> answered <n> p50 <ns> p90 <ns> p99 <ns> p999 <ns>
//! max <ns> gap <ns> left <n> again <n> moved <n> relinks <n> codes
//! <code>:<n>,...`: the writes due in the window (flat out: answered in it),
//! their delays, the longest stretch of the window in which one of the
//! resource's two groups gave no answer, the
//! writes still not answered at the drain's end (each counted at its wait so
//! far), and what went again. Then `all` in the same form over every
//! resource, `late <p99 ns> <max ns>`, how long after its due moment a write
//! left this client, and `cpu <ms> of <ms>`, its own processor time over the
//! window.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::fd::AsFd;
use std::time::Duration;

use io::clock;
use io::load::watch;
use kernel::resource_id;
use nix::poll::{ppoll, PollFd, PollFlags};
use nix::sys::time::TimeSpec;
use wire::answer::{answer, DONE};
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::value::{put_value, Value};
use wire::Keys;

const PROJECT: &str = "shop";
/// SHAPES 11.7's codes that name a later try (as `io`'s `load` reads them).
const UNKNOWN: u8 = 91;
const NO_LEADER: u8 = 140;
const MOVED: u8 = 141;
const RETRY: u8 = 142;
const GAP: u8 = 144;
const AGAIN_NS: u64 = 5_000_000;
/// The most asks a frame, as PERF-09's frame has.
const FRAME: usize = 64;
const MS: u64 = 1_000_000;
const SEC: u64 = 1_000_000_000;

/// Delays by powers of two, each cut in 32: a bucket is within 3 % of its
/// value.
#[derive(Clone)]
struct Hist {
    n: Vec<u64>,
    count: u64,
    max: u64,
}

impl Hist {
    fn new() -> Hist {
        Hist { n: vec![0; 64 * 32], count: 0, max: 0 }
    }
    fn ix(v: u64) -> usize {
        if v < 32 {
            return v as usize;
        }
        let top = 63 - v.leading_zeros() as usize;
        (top - 4) * 32 + ((v >> (top - 5)) & 31) as usize
    }
    /// The top of bucket `i`.
    fn top(i: usize) -> u64 {
        if i < 32 {
            return i as u64;
        }
        let (e, m) = (i / 32 + 4, (i % 32) as u64);
        ((32 + m + 1) << (e - 5)) - 1
    }
    fn add(&mut self, v: u64) {
        self.n[Hist::ix(v)] += 1;
        self.count += 1;
        self.max = self.max.max(v);
    }
    fn pool(&mut self, o: &Hist) {
        for (a, b) in self.n.iter_mut().zip(&o.n) {
            *a += b;
        }
        self.count += o.count;
        self.max = self.max.max(o.max);
    }
    fn q(&self, per: u64) -> u64 {
        let want = (self.count * per).div_ceil(1_000_000).max(1);
        let mut seen = 0;
        for (i, c) in self.n.iter().enumerate() {
            seen += c;
            if seen >= want {
                return Hist::top(i).min(self.max);
            }
        }
        0
    }
}

struct Pend {
    ask: u64,
    copy: u64,
    slot: u16,
    before: u64,
    due: u64,
    /// In the window: due in it, or for a flat out flow sent in it.
    timed: bool,
    went: bool,
    waits: bool,
    done: bool,
}

#[derive(Default)]
struct Slot {
    last: u64,
    open: VecDeque<u64>,
}

struct Flow {
    name: String,
    id: [u8; 16],
    stream: u64,
    period: u64,
    phase: u64,
    window: usize,
    rows: u64,
    /// Each row's partition and its slot, the two groups' in turn.
    parts: Vec<(Box<str>, u16)>,
    value: Vec<u8>,
    /// With `--answered`: every answered write's number, each written with a
    /// value of its own.
    kept: Option<Vec<u64>>,
    host: usize,
    /// Its link's key beside the host: its own number, or 0 for the shared.
    key: usize,
    next: u64,
    /// Writes from `base` on; `live` of them not answered.
    base: u64,
    pend: VecDeque<Pend>,
    live: usize,
    again: BTreeSet<u64>,
    hold: u64,
    ix: Vec<u16>,
    slots: Vec<Slot>,
    /// The timed writes' first number and its due moment.
    first: u64,
    t0: u64,
    hist: Hist,
    answered: u64,
    /// Each half's last answer (a resource's two groups hold half its slots
    /// each), and the longest stretch in which a half had none.
    last_answer: [u64; 2],
    halves: [bool; 2],
    gap: u64,
    resent: u64,
    moved: u64,
    relinks: u64,
    codes: BTreeMap<u8, u64>,
}

impl Flow {
    /// Paced write `k`'s moment after the first's. Past 1,000 a second the
    /// writes due in each millisecond go together at its end, as a busy
    /// server's many clients' writes come in frames, not one by one.
    fn due(&self, k: u64) -> u64 {
        let at = k * self.period;
        if self.period < MS {
            at.div_ceil(MS) * MS
        } else {
            at
        }
    }
}

struct Lk {
    s: Option<TcpStream>,
    host: usize,
    ask: u64,
    /// Asks from `base` on: the flow and the write.
    asks: VecDeque<(u32, u64)>,
    base: u64,
    frame: Vec<u8>,
    in_frame: usize,
    out: Vec<u8>,
    inb: Vec<u8>,
    retry_at: u64,
}

struct Drive {
    hosts: Vec<SocketAddr>,
    names: Vec<String>,
    flows: Vec<Flow>,
    links: BTreeMap<(usize, usize), usize>,
    lks: Vec<Lk>,
    /// Filling: only fill writes go, flat out.
    filling: bool,
    timed_from: u64,
    timed_to: u64,
    /// No new write after this moment.
    end: u64,
    patience: u64,
    late: Hist,
    total: u64,
}

impl Drive {
    fn link(&mut self, key: usize, host: usize) -> usize {
        if let Some(&l) = self.links.get(&(key, host)) {
            return l;
        }
        self.lks.push(Lk {
            s: None,
            host,
            ask: 0,
            asks: VecDeque::new(),
            base: 1,
            frame: Vec::new(),
            in_frame: 0,
            out: Vec::new(),
            inb: Vec::new(),
            retry_at: 0,
        });
        self.links.insert((key, host), self.lks.len() - 1);
        self.lks.len() - 1
    }

    fn dial(&mut self, l: usize) -> bool {
        let now = clock::steady_ns();
        let k = &mut self.lks[l];
        if k.s.is_some() {
            return true;
        }
        if now < k.retry_at {
            return false;
        }
        let Ok(s) = TcpStream::connect_timeout(&self.hosts[k.host], Duration::from_millis(200)) else {
            k.retry_at = clock::steady_ns() + 20 * MS;
            return false;
        };
        let _ = s.set_nodelay(true);
        s.set_nonblocking(true).expect("drive: a link that waits for nothing");
        let h = Hello {
            project: PROJECT,
            version: VERSION,
            lowest: VERSION,
            role: Role::Client,
            member: [0; 16],
            nonce: clock::random16().expect("drive: random bytes"),
        };
        let mut f = Vec::new();
        begin(&mut f);
        put_hello(&mut f, &h).expect("drive: a hello");
        seal(&mut f, VERSION, &[]).expect("drive: a frame");
        k.out = f;
        k.inb.clear();
        k.frame.clear();
        k.in_frame = 0;
        k.base = k.ask + 1;
        k.asks.clear();
        k.s = Some(s);
        true
    }

    /// The link broke: each flow on it sends its writes again, on the next
    /// server.
    fn broke(&mut self, l: usize) {
        let host = self.lks[l].host;
        self.lks[l].s = None;
        self.lks[l].retry_at = clock::steady_ns() + 20 * MS;
        let keys: Vec<usize> = self.links.iter().filter(|(_, &v)| v == l).map(|(k, _)| k.0).collect();
        for i in 0..self.flows.len() {
            if self.flows[i].host == host && keys.contains(&self.flows[i].key) {
                self.next_server(i, (host + 1) % self.hosts.len());
            }
        }
    }

    fn next_server(&mut self, i: usize, to: usize) {
        let f = &mut self.flows[i];
        f.host = to;
        f.relinks += 1;
        for (k, p) in f.pend.iter_mut().enumerate() {
            if !p.done && !p.waits {
                p.waits = true;
                f.again.insert(f.base + k as u64);
            }
        }
        f.hold = 0;
    }

    fn put(&mut self, i: usize, l: usize, n: u64) {
        let k = &mut self.lks[l];
        if k.in_frame == 0 {
            begin(&mut k.frame);
        }
        k.ask += 1;
        k.asks.push_back((i as u32, n));
        let f = &mut self.flows[i];
        let part = &f.parts[(n % f.rows) as usize].0;
        let p = &mut f.pend[(n - f.base) as usize];
        if p.went {
            p.copy += 1;
        }
        p.went = true;
        p.waits = false;
        p.ask = k.ask;
        let slot = &f.slots[usize::from(f.ix[usize::from(p.slot)]) - 1];
        let head = AskHead {
            ask: k.ask,
            kind: AskKind::Write,
            resource: f.id,
            check: None,
            stream: f.stream,
            number: n,
            floor: slot.open.front().copied().unwrap_or(n).min(n),
            copy: p.copy,
            call_id: n,
            time_left: 5_000,
            before: p.before,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let at = begin_ask(&mut k.frame, &head);
        let rows = [Step::Text(part), Step::Text("r")];
        if f.kept.is_some() {
            f.value.clear();
            put_value(&mut f.value, &Value::Text(token(f.stream, n)));
        }
        put_ask_write(&mut k.frame, Type::Update, &rows, &[], None, Some(&f.value), Guard::None);
        let _ = end_message(&mut k.frame, at, 0);
        k.in_frame += 1;
        if k.in_frame == FRAME {
            Drive::seal(k);
        }
    }

    fn seal(k: &mut Lk) {
        if k.in_frame > 0 {
            seal(&mut k.frame, VERSION, &[]).expect("drive: a frame");
            k.out.extend_from_slice(&k.frame);
            k.in_frame = 0;
        }
    }

    /// Sends what is due of flow `i`; the next moment it wants to be asked.
    fn send(&mut self, i: usize, now: u64) -> u64 {
        let (host, key) = (self.flows[i].host, self.flows[i].key);
        let l = self.link(key, host);
        if !self.dial(l) {
            if self.hosts.len() > 1 && now >= self.lks[l].retry_at.saturating_sub(MS) {
                self.next_server(i, (host + 1) % self.hosts.len());
            }
            return now + 5 * MS;
        }
        if self.patience > 0 && !self.filling {
            let f = &self.flows[i];
            if f.pend.front().is_some_and(|p| !p.done && !p.waits && now > p.due.max(f.hold) + self.patience) {
                // Every write waits from here again before it moves again.
                self.flows[i].hold = now;
                self.next_server(i, (host + 1) % self.hosts.len());
                self.flows[i].hold = now + 1;
                return now + 1;
            }
        }
        if now < self.flows[i].hold {
            return self.flows[i].hold;
        }
        while let Some(n) = self.flows[i].again.pop_first() {
            self.flows[i].resent += 1;
            self.put(i, l, n);
        }
        loop {
            let f = &mut self.flows[i];
            let fill = self.filling;
            if fill && f.next > f.rows {
                return u64::MAX;
            }
            if f.live >= f.window || self.lks[l].out.len() > 1 << 20 {
                return u64::MAX;
            }
            let due = if fill || f.period == 0 { now } else { f.t0 + f.phase + f.due(f.next - f.first) };
            if due > now {
                return due;
            }
            if !fill && due >= self.end {
                return u64::MAX;
            }
            let n = f.next;
            f.next += 1;
            let slot = f.parts[(n % f.rows) as usize].1;
            let place = &mut f.ix[usize::from(slot)];
            if *place == 0 {
                f.slots.push(Slot::default());
                *place = f.slots.len() as u16;
            }
            let s = &mut f.slots[usize::from(*place) - 1];
            let before = std::mem::replace(&mut s.last, n);
            s.open.push_back(n);
            let timed = !fill && due >= self.timed_from && due < self.timed_to;
            f.pend.push_back(Pend {
                ask: 0,
                copy: 0,
                slot,
                before,
                due,
                timed,
                went: false,
                waits: false,
                done: false,
            });
            f.live += 1;
            if timed && f.period > 0 {
                self.late.add(now - due);
            }
            self.put(i, l, n);
        }
    }

    fn write(&mut self, l: usize) {
        let k = &mut self.lks[l];
        Drive::seal(k);
        let mut at = 0;
        let mut bad = false;
        if let Some(s) = k.s.as_mut() {
            while at < k.out.len() {
                match s.write(&k.out[at..]) {
                    Ok(0) => {
                        bad = true;
                        break;
                    }
                    Ok(n) => at += n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => {
                        bad = true;
                        break;
                    }
                }
            }
        }
        k.out.drain(..at);
        if bad {
            self.broke(l);
        }
    }

    fn read(&mut self, l: usize, buf: &mut [u8]) {
        loop {
            let k = &mut self.lks[l];
            let Some(s) = k.s.as_mut() else { return };
            match s.read(buf) {
                Ok(0) => return self.broke(l),
                Ok(n) => {
                    k.inb.extend_from_slice(&buf[..n]);
                    if n < buf.len() {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return self.broke(l),
            }
        }
        let inb = std::mem::take(&mut self.lks[l].inb);
        let mut at = 0;
        while inb.len() - at >= 12 {
            let len = u32::from_le_bytes([inb[at + 4], inb[at + 5], inb[at + 6], inb[at + 7]]);
            let end = at + 12 + len as usize;
            if inb.len() < end {
                break;
            }
            self.frame(l, &inb[at..end]);
            at = end;
        }
        let mut inb = inb;
        inb.drain(..at);
        self.lks[l].inb = inb;
    }

    fn frame(&mut self, l: usize, bytes: &[u8]) {
        let now = clock::steady_ns();
        let read = frame::read(bytes, CAP).expect("drive: a frame that does not read");
        let mut keys = Keys::new();
        for m in read.messages() {
            if m.verb != ANSWER {
                continue;
            }
            let a = answer(m.flags, m.body, &mut keys).expect("drive: an answer that does not read");
            let k = &mut self.lks[l];
            let Some(&(i, n)) = a.ask.checked_sub(k.base).and_then(|at| k.asks.get(at as usize)) else { continue };
            // The numbers below the first ask not answered go.
            k.asks[(a.ask - k.base) as usize].1 = 0;
            while k.asks.front().is_some_and(|x| x.1 == 0) {
                k.asks.pop_front();
                k.base += 1;
            }
            let i = i as usize;
            let f = &mut self.flows[i];
            if n < f.base {
                continue;
            }
            let p = &mut f.pend[(n - f.base) as usize];
            if p.done || p.waits || p.ask != a.ask {
                continue;
            }
            if a.code == DONE {
                p.done = true;
                if let Some(k) = &mut f.kept {
                    k.push(n);
                }
                let (timed, due, slot) = (p.timed, p.due, p.slot);
                f.live -= 1;
                self.total += 1;
                let s = &mut f.slots[usize::from(f.ix[usize::from(slot)]) - 1];
                if let Some(at) = s.open.iter().position(|&x| x == n) {
                    s.open.remove(at);
                }
                while f.pend.front().is_some_and(|p| p.done) {
                    f.pend.pop_front();
                    f.base += 1;
                }
                if timed {
                    f.hist.add(now - due);
                }
                if now >= self.timed_from {
                    f.answered += u64::from(now < self.timed_to);
                    // An answer past the window's end closes a stretch that
                    // began in it.
                    let last = f.last_answer[half(slot)];
                    f.gap = f.gap.max(now.min(self.timed_to).saturating_sub(last.max(self.timed_from)));
                }
                f.last_answer[half(slot)] = now;
                f.halves[half(slot)] = true;
                continue;
            }
            let later = matches!(a.code, UNKNOWN | NO_LEADER | RETRY | GAP | MOVED) || (70..=89).contains(&a.code);
            assert!(later, "drive: write {n} of {} refused with code {}", f.name, a.code);
            *f.codes.entry(a.code).or_default() += 1;
            p.waits = true;
            f.again.insert(n);
            f.hold = f.hold.max(now + a.retry_after.map_or(AGAIN_NS, |ms| ms.max(1) * MS));
            if a.code == MOVED {
                if let Some(to) = a.moved_to.and_then(|w| self.names.iter().position(|h| h == w)) {
                    if to != f.host {
                        f.moved += 1;
                        self.next_server(i, to);
                    }
                }
            }
        }
    }

    /// One pass: every flow asked, every link written, a wait to the next
    /// due moment, every link read.
    fn pass(&mut self, until: u64, buf: &mut [u8]) {
        let mut next = until;
        for i in 0..self.flows.len() {
            let now = clock::steady_ns();
            next = next.min(self.send(i, now));
        }
        for l in 0..self.lks.len() {
            self.write(l);
        }
        let now = clock::steady_ns();
        let wait = next.saturating_sub(now).min(5 * MS);
        let ready: Vec<usize> = {
            let mut at = Vec::new();
            let mut fds = Vec::new();
            for (l, k) in self.lks.iter().enumerate() {
                if let Some(s) = &k.s {
                    let mut flags = PollFlags::POLLIN;
                    if !k.out.is_empty() {
                        flags |= PollFlags::POLLOUT;
                    }
                    at.push(l);
                    fds.push(PollFd::new(s.as_fd(), flags));
                }
            }
            let _ = ppoll(&mut fds, Some(TimeSpec::from_duration(Duration::from_nanos(wait))), None);
            let hot = PollFlags::POLLIN | PollFlags::POLLHUP | PollFlags::POLLERR;
            at.into_iter()
                .zip(&fds)
                .filter(|(_, f)| f.revents().is_some_and(|r| r.intersects(hot)))
                .map(|x| x.0)
                .collect()
        };
        for l in ready {
            self.read(l, buf);
        }
    }
}

/// A write's own value under `--answered`, as `kept` looks for it.
fn token(stream: u64, n: u64) -> String {
    format!("drive-{stream:016x}-{n:010}")
}

/// The half of a resource slot `slot` is in: its group.
fn half(slot: u16) -> usize {
    usize::from(slot / 2048)
}

/// Row `k`'s partition, `p<k>` with as many `x` behind it as put it in group
/// `k % 2`'s half, and its slot: writes in number order go to a resource's
/// two groups in turn.
fn part(k: u64) -> (Box<str>, u16) {
    let mut name = format!("p{k}");
    loop {
        let slot = wire::slot::slot_of(name.as_bytes(), wire::slot::SLOT_MASK);
        if half(slot) as u64 == k % 2 {
            return (name.into(), slot);
        }
        name.push('x');
    }
}

fn cpu_ns() -> u64 {
    // The process's own processor time: the scheduler's count of its one
    // thread, in nanoseconds.
    let s = std::fs::read_to_string("/proc/self/schedstat").expect("drive: /proc/self/schedstat");
    s.split_whitespace().next().and_then(|v| v.parse().ok()).expect("drive: a schedstat line")
}

fn usage(why: &str) -> ! {
    eprintln!("drive: {why}");
    std::process::exit(2)
}

fn flows(spec: &str, at: &mut usize) -> Vec<Flow> {
    let mut m: BTreeMap<&str, &str> = BTreeMap::new();
    for part in spec.split(',') {
        let (k, v) = part.split_once('=').unwrap_or_else(|| usage(&format!("`{part}` is not <name>=<value>")));
        if !["name", "from", "n", "rate", "window", "rows", "bytes", "link"].contains(&k) {
            usage(&format!("no flow setting `{k}`"));
        }
        m.insert(k, v);
    }
    let num = |k: &str, or: u64| m.get(k).map_or(or, |v| v.parse().unwrap_or_else(|_| usage(&format!("{k}={v}"))));
    let prefix = m.get("name").copied().unwrap_or_else(|| usage("a flow needs name="));
    let (from, n, rate) = (num("from", 0), num("n", 1), num("rate", 0));
    let shared = m.get("link").is_some_and(|v| *v == "shared");
    (from..from + n)
        .map(|k| {
            *at += 1;
            let name = format!("{prefix}{k}");
            let mut value = Vec::new();
            put_value(&mut value, &Value::Text("v".repeat(num("bytes", 100) as usize)));
            let period = SEC.checked_div(rate).unwrap_or(0);
            let nonce = u64::from_le_bytes(clock::random16().expect("drive: random bytes")[..8].try_into().unwrap());
            Flow {
                id: resource_id(PROJECT, &name),
                name,
                // A client's stream: its two top bits say a reader's or a
                // server's own, so they stay 0.
                stream: nonce >> 2,
                period,
                phase: (*at as u64 * 7919 % 1000) * period / 1000,
                window: num("window", 256) as usize,
                rows: num("rows", 1000).max(1),
                parts: (0..num("rows", 1000).max(1)).map(part).collect(),
                value,
                kept: None,
                host: 0,
                key: if shared { 0 } else { *at },
                next: 1,
                base: 1,
                pend: VecDeque::new(),
                live: 0,
                again: BTreeSet::new(),
                hold: 0,
                ix: vec![0; 4096],
                slots: Vec::new(),
                first: 1,
                t0: 0,
                hist: Hist::new(),
                answered: 0,
                last_answer: [0; 2],
                halves: [false; 2],
                gap: 0,
                resent: 0,
                moved: 0,
                relinks: 0,
                codes: BTreeMap::new(),
            }
        })
        .collect()
}

fn line(name: &str, h: &Hist, answered: u64, gap: u64, left: u64, f: (u64, u64, u64), codes: &BTreeMap<u8, u64>) {
    let codes: Vec<String> = codes.iter().map(|(c, n)| format!("{c}:{n}")).collect();
    println!(
        "{name} answered {answered} p50 {} p90 {} p99 {} p999 {} max {} gap {gap} left {left} again {} moved {} relinks {} codes {}",
        h.q(500_000),
        h.q(900_000),
        h.q(990_000),
        h.q(999_000),
        h.max,
        f.0,
        f.1,
        f.2,
        if codes.is_empty() { "-".into() } else { codes.join(",") }
    );
}

/// `drive picture <host> <resource>`: one watcher of the whole resource;
/// prints `pictured <rows> <ns>` once it has both groups' pictures whole.
fn picture(host: &str, resource: &str) {
    let from = clock::steady_ns();
    let o = watch::Opts { project: PROJECT.into(), host: host.into(), resource: resource.into(), links: 1, tls: None };
    let (w, _threads) = watch::start(&o).unwrap_or_else(|e| usage(&e));
    while w.pictured.load(std::sync::atomic::Ordering::Acquire) == 0 {
        if w.broken.load(std::sync::atomic::Ordering::Acquire) > 0 || clock::steady_ns() - from > 120 * SEC {
            println!("picture broken");
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    println!("pictured {} {}", w.rows.load(std::sync::atomic::Ordering::Acquire), clock::steady_ns() - from);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [verb, host, resource] = args.as_slice() {
        if verb == "picture" {
            return picture(host, resource);
        }
    }
    // A timer's slack of 1 ns in place of 50 µs, so a due write leaves on time.
    let _ = std::fs::write("/proc/self/timerslack_ns", "1");
    let (mut hosts, mut fl, mut fill, mut warm, mut secs, mut patience, mut drain) =
        (Vec::new(), Vec::new(), false, 2u64, 10u64, 0u64, 5u64);
    let mut answers: Option<String> = None;
    let mut it = args.iter();
    let mut at = 0;
    while let Some(a) = it.next() {
        let mut v = || it.next().unwrap_or_else(|| usage(&format!("{a} needs a value"))).as_str();
        match a.as_str() {
            "--hosts" => hosts = v().split(',').map(String::from).collect(),
            "--flow" => fl.extend(flows(v(), &mut at)),
            "--fill" => fill = true,
            "--answered" => answers = Some(v().to_string()),
            "--warm" => warm = v().parse().unwrap_or_else(|_| usage("--warm")),
            "--secs" => secs = v().parse().unwrap_or_else(|_| usage("--secs")),
            "--patience" => patience = v().parse().unwrap_or_else(|_| usage("--patience")),
            "--drain" => drain = v().parse().unwrap_or_else(|_| usage("--drain")),
            _ => usage(&format!("no option {a}")),
        }
    }
    if hosts.is_empty() || fl.is_empty() {
        usage("--hosts and --flow are needed");
    }
    if answers.is_some() {
        fl.iter_mut().for_each(|f| f.kept = Some(Vec::new()));
    }
    let mut d = Drive {
        hosts: hosts.iter().map(|h| h.parse().unwrap_or_else(|_| usage(&format!("no address {h}")))).collect(),
        names: hosts,
        flows: fl,
        links: BTreeMap::new(),
        lks: Vec::new(),
        filling: fill,
        timed_from: u64::MAX,
        timed_to: u64::MAX,
        end: u64::MAX,
        patience: patience * MS,
        late: Hist::new(),
        total: 0,
    };
    let mut buf = vec![0u8; 256 << 10];
    if fill {
        let from = clock::steady_ns();
        while d.flows.iter().any(|f| f.next <= f.rows || f.live > 0) {
            d.pass(u64::MAX, &mut buf);
        }
        println!("filled {}", clock::steady_ns() - from);
        d.filling = false;
    }
    let t0 = clock::steady_ns() + 10 * MS;
    d.timed_from = t0 + warm * SEC;
    d.timed_to = d.timed_from + secs * SEC;
    d.end = d.timed_to;
    for f in &mut d.flows {
        f.first = f.next;
        f.t0 = t0;
        f.last_answer = [t0; 2];
        f.gap = 0;
        (f.resent, f.moved, f.relinks) = (0, 0, 0);
        f.codes.clear();
    }
    while clock::steady_ns() < d.timed_from {
        d.pass(d.timed_from, &mut buf);
    }
    println!("window start");
    let (c0, w0) = (cpu_ns(), clock::steady_ns());
    while clock::steady_ns() < d.timed_to {
        d.pass(d.timed_to, &mut buf);
    }
    println!("window end");
    let (c1, w1) = (cpu_ns(), clock::steady_ns());
    let stop = clock::steady_ns() + drain * SEC;
    while clock::steady_ns() < stop && d.flows.iter().any(|f| f.live > 0) {
        d.pass(stop, &mut buf);
    }
    if let Some(path) = answers {
        let mut out = String::new();
        for f in &d.flows {
            for n in f.kept.iter().flatten() {
                out += &format!("{} {} {}\n", f.name, f.parts[(n % f.rows) as usize].0, token(f.stream, *n));
            }
        }
        std::fs::write(path, out).expect("drive: the answered file");
    }
    let now = clock::steady_ns();
    let mut all = Hist::new();
    let (mut answered, mut gap, mut lefts, mut resent, mut moved, mut relinks) = (0, 0, 0, 0, 0, 0);
    let mut codes: BTreeMap<u8, u64> = BTreeMap::new();
    for f in &mut d.flows {
        let mut left = 0;
        for p in f.pend.iter().filter(|p| p.timed && !p.done) {
            f.hist.add(now - p.due);
            left += 1;
        }
        // A stretch still open at the window's end counts too.
        // A half none of the flow's partitions is in has no stretch.
        for h in (0..2).filter(|&h| f.halves[h]) {
            f.gap = f.gap.max(d.timed_to.saturating_sub(f.last_answer[h].max(d.timed_from)));
        }
        line(&format!("flow {}", f.name), &f.hist, f.answered, f.gap, left, (f.resent, f.moved, f.relinks), &f.codes);
        all.pool(&f.hist);
        answered += f.answered;
        gap = gap.max(f.gap);
        lefts += left;
        resent += f.resent;
        moved += f.moved;
        relinks += f.relinks;
        for (c, n) in &f.codes {
            *codes.entry(*c).or_default() += n;
        }
    }
    line("all", &all, answered, gap, lefts, (resent, moved, relinks), &codes);
    println!("late {} {}", d.late.q(990_000), d.late.max);
    println!("cpu {} of {}", (c1 - c0) / MS, (w1 - w0) / MS);
}
