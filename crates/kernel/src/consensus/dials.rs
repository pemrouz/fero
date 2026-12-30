//! The dials of Node's own Raft (spec/SHELL.md 2.6): what a shell, a test
//! world or a row sets, each with the shell's first value.

/// The dials of Node's own Raft (spec/SHELL.md 2.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A Raft tick's length in milliseconds of the steady clock: 50 in the
    /// shell, 1 under a test world.
    pub tick_ms: u64,
    /// The most bytes of committed entries one `Ready` hands out.
    pub committed_per_ready: u64,
    /// The most bytes in flight to one follower.
    pub inflight_bytes: u64,
    /// The most bytes of entries not yet committed.
    pub uncommitted: u64,
    /// The most writes a leader grants a client of a group at a time
    /// (spec/SURFACE.md 5.19 pick 11): the server key `write.grant`.
    pub grant: u64,
    /// The most bytes of batches a copy keeps in memory above its floor:
    /// past it the floor rises above the slowest voter's match, never
    /// above the applied index.
    pub memory_cap: u64,
    /// How long a member link may go with no frame before Node sends it a
    /// `PING`, in milliseconds (`link-pings.1`).
    pub ping_ms: u64,
    /// The longest a member link goes with no `PING`, whatever else went,
    /// in milliseconds.
    pub ping_most_ms: u64,
    /// The number of the first row this Node hands out in this life, its
    /// own numbers counting on from it (spec/SHELL.md 2.15): under
    /// `Threads::One` the life's first chain number (1 for a new dir; a
    /// boot gives the next one), so its own numbers are its chain numbers;
    /// under `Threads::Group` 1, the journal thread giving each row its
    /// chain number.
    pub first_chain: u64,
    /// Whether each open restores its copies, as a reopen in one life
    /// does (spec/SHELL.md 5.1): in a life that began on a journal holding
    /// rows, and on the disk form, whose take reads each table's rows from
    /// the files of earlier server starts (spec/DISK.md 2.3). Such a
    /// restore's pieces may number their rows from 1 and need not end at
    /// this life's own chain number, and a table with no row comes as one
    /// empty last piece. Every other maker under `Threads::One` sets it to
    /// `first_chain > 1`.
    pub held: bool,
    /// A test's transfer: a group and a server, by its place in `hosts`; a
    /// copy that gains that group of any resource transfers it there at
    /// once, once that host is a voter (spec/HEAL.md 2.1). The
    /// group [`Dials::EVERY_GROUP`] names every group (spec/SHELL.md 5.5,
    /// "The server pins": both groups' leaders on one server).
    pub transfer: Option<(u16, u32)>,
    /// Whether Node pings every member link that is up, whether or not it
    /// holds a group (`link-pings.1`; spec/SHELL.md 2.2): on in the shell,
    /// so a member link does not fall silent before the first open; off
    /// under the world, whose lines it would move.
    pub ping_idle: bool,
    /// Whether every member is each copy's voter from the start, as slice
    /// 1's Raft took them, and no heal is made: on only in the kernel's
    /// rows that play peers by hand; off, a group starts at its founder
    /// alone and grows (spec/HEAL.md 2.4, "The config").
    pub members_vote: bool,
}

impl Dials {
    /// The transfer's group that names every group.
    pub const EVERY_GROUP: u16 = u16::MAX;
}

impl Default for Dials {
    /// The shell's first values.
    fn default() -> Dials {
        Dials {
            tick_ms: 50,
            committed_per_ready: 64 << 10,
            inflight_bytes: 8 << 20,
            uncommitted: 16 << 20,
            grant: 256,
            memory_cap: 64 << 20,
            ping_ms: 100,
            ping_most_ms: 1_000,
            first_chain: 1,
            held: false,
            transfer: None,
            ping_idle: false,
            members_vote: false,
        }
    }
}
