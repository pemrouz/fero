//! Saved rows on their way between two servers (spec/DISK.md 2.15): three
//! real servers, one of them long away; and the rows a raw member on a real
//! server's port can show, the limits the one they come to keeps.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, RealDisk};
use ::io::line::TAKE_ROOM;
use ::io::room::Room;
use ::io::server::Server;
use ::io::tape::{Threads, Trace};
use kernel::members::peer_id;
use wire::change::Step;
use wire::code::EXPIRED;
use wire::file::Header;
use wire::flow::{put_log_read, At, Start, Until};
use wire::frame::{self, messages};
use wire::raft::{Head, MOST};
use wire::raft_heal::{self, put_first_chunk, FirstChunk, Message, Snapshot, Verb};
use wire::slot::{slot_of, SLOT_MASK};
use wire::snapshot;
use wire::start::Table;
use wire::tape::Group;
use wire::Version;

use super::client::{hello, sealed};
use super::drows::read_frame;
use super::fault::{FaultDisk, Op, World};
use super::logs::{read_link, Seen};
use super::lrows::{disk, member_hello};
use super::root::{Root, ROWS};
use super::server::{group_is, halted, leads, lower_of_two, open, turn_all, turn_until};
use super::{who, Row};
use crate::check;

pub const FILL_ROWS: &[(&str, Row)] = &[
    ("a_server_takes_two_files_at_once_and_refuses_a_third", a_server_takes_two_files_at_once_and_refuses_a_third),
    ("a_file_is_used_only_once_it_is_whole", a_file_is_used_only_once_it_is_whole),
    ("saved_rows_go_no_faster_than_the_byte_rate", saved_rows_go_no_faster_than_the_byte_rate),
];

/// The server that is away.
pub const AWAY: usize = 2;

/// Each group's commit as server `s` knows it, and what it has applied.
pub fn stands(s: &Server) -> [(u64, u64); 2] {
    let st = s.stats();
    [0, 1].map(|g: usize| (st.commit[g].load(Ordering::Acquire), st.applied[g].load(Ordering::Acquire)))
}

/// Three computers, and what was written while the third was away.
pub struct Three {
    pub roots: Vec<Root>,
    /// The two that stayed.
    pub here: Vec<Server>,
    /// The last stream that wrote, and each row's last answered write of it.
    pub last: (u64, BTreeMap<u64, u64>),
    /// The index of each group's newest saved rows on the third, as it left.
    pub had: [u64; 2],
}

impl Three {
    /// The groups grow to the three, the third goes, and the other two save
    /// more than once, past what the leader keeps in
    /// memory.
    #[track_caller]
    pub fn away(threads: Threads, bulk: u64) -> Three {
        Three::away_after(threads, bulk, (ROWS, 2000), Arc::new(RealDisk))
    }

    /// The same, the first on `disk`, and `n` writes over `rows` rows.
    #[track_caller]
    pub fn away_after(threads: Threads, bulk: u64, (rows, n): (u64, u64), disk: Arc<dyn Disk>) -> Three {
        let mut roots = Root::cluster(3, threads, 512 << 10);
        for r in &mut roots {
            (r.lead, r.memory, r.bulk, r.rows) = (Some(0), 1 << 20, bulk, rows);
        }
        let real = || Arc::new(RealDisk) as Arc<dyn Disk>;
        let on = [disk, real(), real()];
        let mut here: Vec<Server> = roots.iter().zip(on).map(|(r, d)| r.began(d).unwrap()).collect();
        let all: Vec<&Server> = here.iter().collect();
        let grown =
            || leads(all[0]) && (0..2).all(|g| all.iter().all(|s| group_is(s, g, |_, _, members| members == [3, 0])));
        assert!(turn_all(&all, &mut Room::new(TAKE_ROOM), 30_000, grown), "three voters, and the first leads");
        roots[0].wrote(&all, 0x10, 200);
        let gone = here.pop().unwrap();
        assert!(gone.stop());
        let had = [0, 1].map(|g| roots[AWAY].newest(g).saved.map_or(0, |s| s.index));
        let both: Vec<&Server> = here.iter().collect();
        let last = (0x20, roots[0].wrote(&both, 0x20, n));
        Three { roots, here, last, had }
    }

    /// Turns every server until the third has applied what the first knows
    /// is committed; whether it did in `ms`.
    pub fn caught_up(&self, third: &Server, ms: u64) -> bool {
        let all: Vec<&Server> = self.here.iter().chain([third]).collect();
        turn_all(&all, &mut Room::new(TAKE_ROOM), ms, || {
            let (lead, behind) = (stands(&self.here[0]), stands(third));
            (0..2).all(|g| behind[g].1 >= lead[g].0) || !halted(&self.roots[0].halts).is_empty()
        })
    }

    /// The third's groups stand on later saved rows than it left with.
    #[track_caller]
    pub fn saved_later(&self) {
        for g in 0..2 {
            let now = self.roots[AWAY].newest(g).saved.map_or(0, |s| s.index);
            assert!(now > self.had[usize::from(g)], "group {g}: saved at {now}, and {:?} as it left", self.had);
        }
    }

    /// A reader of the log on `host`, a server of the third's root, reads from
    /// `'earliest'` each change of a slot of group `g` past the rows that came
    /// to it last; and one from a place before those rows ends `expired`.
    #[track_caller]
    pub fn log_begins_after_rows_that_came(&self, all: &[&Server], host: &str, g: u16) {
        let Table::Kept(id) = self.roots[AWAY].newest(0).table else { panic!("the table has no id") };
        let slots: Vec<u16> = (0..self.roots[0].rows).map(|r| slot_of(format!("p{r}").as_bytes(), SLOT_MASK)).collect();
        let its = |s: u16| s / SLOT_MASK.div_ceil(2) == g;
        let alone = |&r: &usize| its(slots[r]) && slots.iter().filter(|s| **s == slots[r]).count() == 1;
        let r = (0..slots.len()).find(alone).expect("a row of the group alone in its slot");
        let (p, slot) = (format!("p{r}"), slots[r]);
        let reads = |host: &str| {
            let mut m = Vec::new();
            let before = [(slot, Version::new(0, 1).unwrap())];
            for (sub, at, start) in [(1, &[][..], Start::Earliest), (2, &before[..], Start::Place)] {
                let rows = [Step::Text(&p), Step::Text("r")];
                put_log_read(&mut m, sub, &id, g, At::Slots(at), (&rows, &[]), start, Until::Never).unwrap();
            }
            let mut sock = TcpStream::connect(host).unwrap();
            sock.write_all(&[hello(), sealed(&m)].concat()).unwrap();
            let seen = Seen::default();
            read_link(sock, slot, Arc::clone(&seen));
            seen
        };
        let (here, there) = (reads(&self.roots[0].hosts[0]), reads(host));
        let had = |s: &Seen, sub| s.lock().unwrap().0.get(&sub).cloned().unwrap_or_default();
        let now = |s: &Seen| had(s, 1).snaps.first().and_then(|s| s.1);
        let base = self.came_at(g, slot);
        // Each told where it starts, and then every change after that.
        let fed = |s, from, n| had(s, 1).snaps.len() == 2 && had(s, 1).seqs.last().copied().unwrap_or(from) == n;
        let fed = || now(&here).is_some_and(|n| fed(&here, 0, n) && fed(&there, base, n));
        let over = || fed() && !had(&there, 2).ends.is_empty();
        let _ = turn_all(all, &mut Room::new(TAKE_ROOM), 10_000, over);
        let n = now(&here).unwrap();
        assert_eq!(had(&here, 1).seqs, (1..=n).collect::<Vec<_>>(), "the log of the first, never replaced");
        let (all, old) = (had(&there, 1), had(&there, 2));
        assert_eq!(
            (&all.seqs, &all.ends),
            (&(base + 1..=n).collect(), &vec![]),
            "of {n}, {base} in the rows that came"
        );
        assert_eq!(all.snaps.iter().map(|s| s.1).collect::<Vec<_>>(), [Some(n), Some(base)], "where it stands");
        assert_eq!((old.seqs, old.ends), (vec![], vec![EXPIRED]), "from a place before them");
    }

    /// The last change of `slot` in the rows that came last to group `g` of
    /// the third's root.
    fn came_at(&self, g: u16, slot: u16) -> u64 {
        let root = &self.roots[AWAY];
        let index = |name: &str| name.rsplit('-').next()?.parse::<u64>().ok();
        let came = root.files(g).into_iter().filter(|n| n.starts_with("came-")).max_by_key(|n| index(n));
        let bytes = fs::read(root.folder(g).join("rows").join(came.expect("rows came"))).unwrap();
        let (head, _) = snapshot::head(&bytes).unwrap();
        head.cursor.clone().find(|c| c.0 == slot).expect("the row is in them").1.seq()
    }

    /// Everyone stops. Then all start again with the third as the leader:
    /// it holds each answered write, and each life replays the same. Its
    /// root.
    #[track_caller]
    pub fn holds_after(mut self, third: Server) -> Root {
        let (halts, (stream, last)) = (Arc::clone(&self.roots[0].halts), std::mem::take(&mut self.last));
        assert!(self.here.drain(..).chain([third]).all(Server::stop));
        for r in &mut self.roots {
            r.lead = Some(2);
        }
        let again: Vec<Server> = self.roots.iter().map(|r| r.began(Arc::new(RealDisk)).unwrap()).collect();
        let all: Vec<&Server> = again.iter().collect();
        assert!(turn_all(&all, &mut Room::new(TAKE_ROOM), 30_000, || leads(all[AWAY])), "the third leads");
        self.roots[AWAY].holds(&all, stream, &last);
        assert!(again.into_iter().all(Server::stop));
        assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
        self.roots[AWAY].replays();
        self.roots.remove(AWAY)
    }
}

/// A raw member on a real server's port, which holds two tables.
struct Member {
    root: Root,
    server: Server,
    s: TcpStream,
    /// The tables' groups.
    groups: Vec<Group>,
    /// The raw member's peer id, and the server's.
    from: u64,
    to: u64,
}

impl Member {
    fn dials() -> Result<Member, String> {
        Member::dials_on(Arc::new(RealDisk))
    }

    fn dials_on(on: Arc<dyn Disk>) -> Result<Member, String> {
        let mut roots = Root::cluster(2, Threads::Shared(2), 64 << 20);
        let low = lower_of_two(&roots[0].hosts);
        let root = roots.remove(1 - low);
        let server = root.start(on);
        open(&server, "stock");
        let ids = || Trace::read(&RealDisk, root.dir.path()).map(|t| t.starts.iter().map(|s| s.0).collect::<Vec<_>>());
        let kept = || ids().is_ok_and(|ids| ids.len() == 4);
        check!(turn_until(&server, 10_000, |_| kept()), "the two tables have no ids");
        let groups = ids().map_err(|e| e.to_string())?;
        let mut s = TcpStream::connect(&root.hosts[root.me]).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_millis(50))).map_err(|e| e.to_string())?;
        s.write_all(&member_hello(&root.hosts, low, 1)).map_err(|e| e.to_string())?;
        let to = peer_id(&::io::root::id(&RealDisk, root.dir.path(), 1).map_err(|e| e.to_string())?);
        Ok(Member { root, server, s, groups, from: peer_id(&disk(low)), to })
    }

    /// Sends the first `part` bytes of saved rows of `group` with no row, as
    /// its first chunk: the whole file when it has no more.
    fn begins(&mut self, group: Group, part: usize) -> Result<(), String> {
        let (index, term) = (1_000, 50);
        let head = snapshot::Head {
            header: Header { epoch: 1, member: [1; 16] },
            own: snapshot::Own { mark: 0, term, vote: 0 },
            group,
            index,
            term,
            offset: 0,
            voters: &[self.from],
            learners: &[],
            config_at: 1,
            cursor: &[(0, Version::ZERO)],
        };
        let mut file = Vec::new();
        let w = snapshot::Writer::new(&mut file, &head);
        let sealed = w.end(&mut file, [], &snapshot::Tables::default());
        snapshot::seal(&mut file, &sealed);
        let bytes = &file[usize::try_from(snapshot::OWN).unwrap()..];
        let size = u64::try_from(bytes.len()).unwrap();
        let bytes = &bytes[..part.min(bytes.len())];
        let last = bytes.len() as u64 == size;
        let (voters, learners) = (&[self.from][..], &[][..]);
        let c = FirstChunk { index, term, voters, learners, size, last, bytes };
        let head = Head { group, incarnation: 0, from: self.from, to: self.to, term };
        let mut f = Vec::new();
        frame::begin(&mut f);
        put_first_chunk(&mut f, &head, &c).map_err(|e| format!("{e:?}"))?;
        frame::seal(&mut f, frame::VERSION, &[]).map_err(|e| format!("{e:?}"))?;
        self.s.write_all(&f).map_err(|e| e.to_string())
    }

    /// The groups whose files it is told did not come, in `ms`.
    fn refused(&mut self, ms: u64) -> Vec<Group> {
        let (end, mut out) = (Instant::now() + Duration::from_millis(ms), Vec::new());
        while Instant::now() < end {
            turn_until(&self.server, 10, |_| false);
            let Some(f) = read_frame(&mut self.s) else { continue };
            for m in messages(&f) {
                let read: Result<Message<'_>, _> = raft_heal::read(m.verb, m.flags, m.body, MOST);
                if let Ok(Message { head, verb: Verb::Snapshot(Snapshot::Lost) }) = read {
                    out.push(head.group);
                }
            }
        }
        out
    }
}

/// `healing-self.18`: of three files that come at once the third is refused
/// at once, and it is taken once one of the others has ended.
fn a_server_takes_two_files_at_once_and_refuses_a_third() -> Result<(), String> {
    let mut m = Member::dials()?;
    let groups = m.groups.clone();
    for &g in &groups[..3] {
        m.begins(g, 40)?;
    }
    let refused = m.refused(500);
    check!(refused == groups[2..3], "of three at once {refused:?} were refused");
    // Begun again on its link, a file gives way to itself.
    m.begins(groups[1], 40)?;
    let refused = m.refused(300);
    check!(refused.is_empty(), "a file begun again: {refused:?} were refused");
    check!(m.server.stop(), "the stop is not clean");
    Ok(())
}

/// `raft-snapshot.8`: a file of which one part came is used for nothing.
fn a_file_is_used_only_once_it_is_whole() -> Result<(), String> {
    let mut m = Member::dials()?;
    let g = m.groups[0];
    m.begins(g, 120)?;
    let refused = m.refused(500);
    check!(refused.is_empty(), "a part of a file: {refused:?} were refused");
    let named = [0, 1].map(|g| m.root.newest(g).saved);
    check!(named == [None, None], "a `start` names {named:?}, of which a part came");
    check!(halted(&m.root.halts).is_empty(), "{:?}", halted(&m.root.halts));
    check!(m.server.stop(), "the stop is not clean");
    Ok(())
}

/// `bulk-rate-cap.1`: the two groups' saved rows take as long as the rate
/// says, but for a chunk of each.
fn saved_rows_go_no_faster_than_the_byte_rate() -> Result<(), String> {
    const RATE: u64 = 128 << 10;
    let t = Three::away(Threads::Shared(2), RATE);
    let begun = Instant::now();
    let third = t.roots[AWAY].began(Arc::new(RealDisk))?;
    check!(t.caught_up(&third, 30_000), "{:?} behind {:?}", stands(&third), stands(&t.here[0]));
    let took = begun.elapsed();
    let sizes = [0, 1].map(|g| {
        let saved = t.roots[AWAY].newest(g).saved.expect("saved rows");
        let size = |name| t.roots[AWAY].folder(g).join("rows").join(name).metadata().map(|m| m.len());
        size(::io::saves::came(&saved)).or_else(|_| size(::io::saves::name(&saved))).unwrap_or(0)
    });
    let bytes = (sizes[0] + sizes[1]).saturating_sub(2 * raft_heal::CHUNK_MOST);
    check!(bytes > RATE, "files of {sizes:?} bytes are too small to say");
    let least = Duration::from_millis(bytes * 1_000 / RATE - 10);
    check!(took >= least, "{sizes:?} bytes came in {took:?}, sooner than {least:?}");
    t.holds_after(third);
    Ok(())
}

/// DISK 2.15: the flush that a whole file waits for is slow, and another
/// start takes the group meanwhile. The file replaces no copy, its sender is
/// told so, and it keeps no later one from coming.
pub fn a_file_for_a_hold_that_fell_is_told_it_did_not_come() -> Result<(), String> {
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut m = Member::dials_on(Arc::clone(&d) as Arc<dyn Disk>)?;
    let Table::Kept(resource) = m.root.newest(0).table else { return Err("the table has no id".into()) };
    let of = Group { resource, group: 0 };
    let (word, hold) = (m.root.newest(0).word, m.root.newest(0).hold);
    let flush = d.pause(&[Op::SyncData], &format!("{word:016x}-*"));
    m.begins(of, usize::MAX)?;
    check!(flush.arrived(), "no flush begins");
    let refused = m.refused(300);
    check!(refused.is_empty(), "a whole file: {refused:?} were refused");
    let line = "fero-hold 1 word=00000000000000ff made=1\n";
    fs::write(m.root.folder(0).join(format!("hold-{}", hold + 1)), line).map_err(|e| e.to_string())?;
    flush.go();
    let refused = m.refused(1_000);
    check!(refused == [of], "its hold is over: {refused:?} were refused");
    check!(halted(&m.root.halts).is_empty(), "{:?}", halted(&m.root.halts));
    check!(m.server.stop(), "the stop is not clean");
    Ok(())
}
