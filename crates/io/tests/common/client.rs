//! A raw client of a server in a test: the bytes it sends, its link's
//! frames, and [`Client`], which reads on a thread of its own.
//!
//! Every ask is of resource `orders` of project `shop`. A stream a group,
//! `100 + g` for writes and `200 + g` for calls, so each group's judge
//! sees its numbers rise one by one.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello};
use wire::value::{put_value, Value};
use wire::version::Version;
use wire::Keys;

/// A frame of `messages`, sealed.
pub fn sealed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(messages);
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// A client's `HELLO` message.
pub fn hello_msg() -> Vec<u8> {
    let mut m = Vec::new();
    let h = Hello::client("shop", VERSION, [6; 16]);
    put_hello(&mut m, &h).unwrap();
    m
}

/// A client's `HELLO`, framed alone.
pub fn hello() -> Vec<u8> {
    sealed(&hello_msg())
}

/// A partition of `orders` whose slot is in group `g`.
pub fn part(g: u16) -> String {
    (0..).map(|i| format!("p{i}")).find(|p| wire::slot::part_group(p.as_bytes()) == g).unwrap()
}

/// The head of ask `ask`, write or call `number` of `stream`.
pub fn head<'a>(ask: u64, kind: AskKind, stream: u64, number: u64, path: &'a [u8], count: u64) -> AskHead<'a> {
    AskHead {
        ask,
        kind,
        // By name: the id is founded, not a hash (spec/HEAL.md 2.3).
        resource: [0; 16],
        check: Some(Check { name: "orders", version: 1, incarnation: 0 }),
        stream,
        number,
        floor: number.min(1),
        copy: 0,
        call_id: ask,
        time_left: 5_000,
        before: number.saturating_sub(1),
        stage: 0,
        path,
        count,
    }
}

/// An `ASK` message under `head`: `value` put at `[key]`, or a remove with
/// none, guarded by `guard`.
pub fn write_under(m: &mut Vec<u8>, head: &AskHead<'_>, key: &[&str], value: Option<&Value>, guard: Guard<'_>) {
    let at = begin_ask(m, head);
    let mut v = Vec::new();
    if let Some(x) = value {
        put_value(&mut v, x);
    }
    let steps: Vec<Step<'_>> = key.iter().map(|k| Step::Text(k)).collect();
    let ty = if value.is_some() { Type::Update } else { Type::Remove };
    put_ask_write(m, ty, &steps, &[], None, value.map(|_| &v[..]), guard);
    end_message(m, at, 0).unwrap();
}

/// An ask's number as the value it writes.
pub fn int(n: u64) -> Value {
    Value::Int(i32::try_from(n).unwrap())
}

/// An `ASK` message, ask `n`: write `number` of stream `100 + g`, of
/// `[<group g's partition>, "r<n>"]`.
pub fn write(m: &mut Vec<u8>, n: u64, number: u64, g: u16) {
    let h = head(n, AskKind::Write, 100 + u64::from(g), number, NO_PATH, 1);
    write_under(m, &h, &[&part(g), &format!("r{n}")], Some(&int(n)), Guard::None);
}

/// An `ASK` message, ask `n`: write `number` of `stream`, of `[<group g's
/// partition>, row]`, guarded as a new row.
pub fn write_row(m: &mut Vec<u8>, n: u64, (stream, number): (u64, u64), (g, row): (u16, &str)) {
    let h = head(n, AskKind::Write, stream, number, NO_PATH, 1);
    write_under(m, &h, &[&part(g), row], Some(&int(n)), Guard::Version(Version::ZERO));
}

/// An `ASK` message under `head`: a call of method `m` with 7.
pub fn call_under(m: &mut Vec<u8>, head: &AskHead<'_>) {
    let at = begin_ask(m, head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(m, "m", &v);
    end_message(m, at, 0).unwrap();
}

/// An `ASK` message: a call of method `m` on `[<group g's partition>,
/// "r"]`, ask `ask`, numbered `number` of stream `200 + g`.
pub fn call(m: &mut Vec<u8>, ask: u64, number: u64, g: u16) {
    call_in(m, ask, (200 + u64::from(g), number), g);
}

/// [`call`], numbered `number` of `stream`.
pub fn call_in(m: &mut Vec<u8>, ask: u64, (stream, number): (u64, u64), g: u16) {
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&part(g)), Step::Text("r")], &[]);
    call_under(m, &head(ask, AskKind::Call, stream, number, &path, 0));
}

/// An `ASK` message: a root call (no row key) of method `m`, ask `ask`.
pub fn root_call(m: &mut Vec<u8>, ask: u64) {
    call_under(m, &head(ask, AskKind::Call, 300, 0, NO_PATH, 0));
}

/// The bytes a link has brought, as whole frames.
#[derive(Default)]
pub struct Frames(Vec<u8>);

impl Frames {
    /// The next whole frame, once its bytes are all there.
    pub fn whole(&mut self) -> Option<Vec<u8>> {
        let len = u32::from_le_bytes(self.0.get(4..8)?.try_into().unwrap());
        let end = 12 + usize::try_from(len).unwrap();
        (self.0.len() >= end).then(|| self.0.drain(..end).collect())
    }

    /// Reads once from `s`: false at the link's end.
    pub fn more(&mut self, s: &mut impl Read) -> std::io::Result<bool> {
        let mut buf = [0; 65536];
        let n = s.read(&mut buf)?;
        self.0.extend_from_slice(&buf[..n]);
        Ok(n > 0)
    }
}

/// The code of the answer to ask `ask` on `s`, once it comes; `None` if
/// the link ends first.
pub fn answer_to(s: &mut TcpStream, ask: u64) -> Option<u8> {
    let mut inb = Frames::default();
    loop {
        while let Some(f) = inb.whole() {
            for m in frame::read(&f, CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                if a.ask == ask {
                    return Some(a.code);
                }
            }
        }
        if !inb.more(s).unwrap_or(false) {
            return None;
        }
    }
}

/// A fresh one-time read of group 0's partition on `s`, sub `sub`: the value
/// of its row `row` once the picture is whole, or the code of its `END`.
pub fn fresh_read(s: &mut TcpStream, id: &[u8; 16], sub: u64, row: &str) -> Result<Option<Vec<u8>>, u8> {
    fresh_read_of(s, id, sub, (&part(0), row))
}

/// The same of partition `p`.
pub fn fresh_read_of(
    s: &mut TcpStream,
    id: &[u8; 16],
    sub: u64,
    (p, row): (&str, &str),
) -> Result<Option<Vec<u8>>, u8> {
    let (mut m, g) = (Vec::new(), wire::slot::part_group(p.as_bytes()));
    wire::flow::put_sub(&mut m, sub, id, wire::flow::ONE_READ, wire::flow::STATE, g, &[], Some(&[Step::Text(p)]))
        .unwrap();
    // A message's second byte is its flags.
    m[1] = wire::flow::FRESH;
    s.write_all(&sealed(&m)).unwrap();
    let mut want = Vec::new();
    wire::change::put_key(&mut want, &[Step::Text(p), Step::Text(row)], &[]);
    let (mut inb, mut keys, mut held) = (Frames::default(), Keys::new(), None);
    loop {
        while let Some(f) = inb.whole() {
            for m in frame::read(&f, CAP).unwrap().messages() {
                if m.verb == frame::END {
                    return Err(wire::flow::end(m.flags, m.body).unwrap().code);
                }
                if m.verb == frame::SNAP {
                    let p = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    assert_eq!(p.sub, sub);
                    let found = p.rows.filter(|r| want.starts_with(r.key.bytes())).last();
                    held = found.map(|r| r.value.to_vec()).or(held);
                    if p.last {
                        return Ok(held);
                    }
                }
            }
        }
        assert!(inb.more(s).expect("an answer in time"), "the link ended before read {sub}'s answer");
    }
}

/// Each answer's leaders as the client read them, by ask.
pub type Leaders = Arc<Mutex<Vec<(u64, Vec<u8>)>>>;

/// A client link reading on a thread of its own: each frame read strictly,
/// each answer kept by ask with its frame's number, and how it ended.
pub struct Client {
    pub sock: TcpStream,
    pub answers: Arc<Mutex<Vec<(u64, u8, u64)>>>,
    pub leaders: Leaders,
    pub flows: Arc<Mutex<Vec<Flowed>>>,
    pub ended: Arc<Mutex<Option<String>>>,
    pub frames: Arc<AtomicU64>,
}

/// A `SNAP`, `DELTA` or `END` as the client read it: its verb, its sub,
/// and for a `DELTA` the group of the first slot it touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flowed {
    pub verb: u8,
    pub sub: u64,
    pub group: Option<u16>,
}

impl Client {
    pub fn new(host: &str) -> Client {
        let mut sock = TcpStream::connect(host).unwrap();
        sock.set_nodelay(true).unwrap();
        sock.write_all(&hello()).unwrap();
        let answers = Arc::new(Mutex::new(Vec::new()));
        let leaders = Arc::new(Mutex::new(Vec::new()));
        let flows = Arc::new(Mutex::new(Vec::new()));
        let ended = Arc::new(Mutex::new(None));
        let frames = Arc::new(AtomicU64::new(0));
        let (a, e, n) = (Arc::clone(&answers), Arc::clone(&ended), Arc::clone(&frames));
        let (fl, le) = (Arc::clone(&flows), Arc::clone(&leaders));
        let mut r = sock.try_clone().unwrap();
        thread::spawn(move || {
            let mut inb = Frames::default();
            let why = loop {
                while let Some(f) = inb.whole() {
                    let k = n.fetch_add(1, Ordering::AcqRel);
                    // The header's version as `cluster-version.1` gives it:
                    // a frame of another is the link's end.
                    if f[1] != VERSION {
                        *e.lock().unwrap() = Some(format!("frame {k} of version {}", f[1]));
                        return;
                    }
                    let Ok(read) = frame::read(&f, CAP) else {
                        *e.lock().unwrap() = Some(format!("frame {k} does not read"));
                        return;
                    };
                    for m in read.messages() {
                        if m.verb == ANSWER {
                            let x = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                            if let Some(c) = x.check {
                                le.lock().unwrap().push((x.ask, c.groups.map(|g| g.leader).collect()));
                            }
                            a.lock().unwrap().push((x.ask, x.code, k));
                        } else if matches!(m.verb, frame::SNAP | frame::DELTA | frame::END) {
                            let sub = wire::Reader::new(m.body).varint().unwrap();
                            let group = match m.verb {
                                frame::DELTA => {
                                    let mut d = wire::flow::delta(m.flags, m.body, &mut Keys::new()).unwrap();
                                    Some(d.touched.next().map_or(0, |(slot, _)| wire::slot::slot_group(slot)))
                                }
                                // A picture's last part: its place's group.
                                frame::SNAP => wire::flow::snap(m.flags, m.body, &mut Keys::new())
                                    .unwrap()
                                    .place
                                    .and_then(|mut p| p.next())
                                    .map(|(slot, _)| wire::slot::slot_group(slot)),
                                _ => None,
                            };
                            fl.lock().unwrap().push(Flowed { verb: m.verb, sub, group });
                        }
                    }
                }
                match inb.more(&mut r) {
                    Ok(true) => {}
                    Ok(false) => break "ended".to_string(),
                    Err(err) => break err.to_string(),
                }
            };
            *e.lock().unwrap() = Some(why);
        });
        Client { sock, answers, leaders, flows, ended, frames }
    }

    pub fn flows(&self) -> Vec<Flowed> {
        self.flows.lock().unwrap().clone()
    }

    pub fn send(&mut self, f: &[u8]) {
        let _ = self.sock.write_all(f);
    }

    pub fn codes(&self, ask: u64) -> Vec<u8> {
        self.answers.lock().unwrap().iter().filter(|a| a.0 == ask).map(|a| a.1).collect()
    }

    /// The leaders each check of ask `ask`'s answers names, by group.
    pub fn leaders(&self, ask: u64) -> Vec<Vec<u8>> {
        self.leaders.lock().unwrap().iter().filter(|a| a.0 == ask).map(|a| a.1.clone()).collect()
    }

    pub fn ended(&self) -> Option<String> {
        self.ended.lock().unwrap().clone()
    }
}
