//! What crosses the line to a kernel thread and back: a call as the main
//! thread hands it over, its answer, and the line queue's items
//! (spec/SHELL.md 2.2, 2.8, 2.15).

use std::thread::Thread;

use kernel::LineCall;
use wire::tape::{kind_call, put_body, Event};

use crate::links::Arrived;
use crate::port::Lane;
use crate::room::Room;

/// A line call, owned, as the main thread hands it over (SHELL 2.2). A
/// call that fills a buffer takes the main thread's [`Room`] and gives it
/// back in its answer (SHELL 2.8); any other call's bytes come back too.
#[derive(Debug)]
pub enum Call {
    /// Call 1: a hand-in's bytes.
    HandIn(Vec<u8>),
    /// Call 2: a take, into the room.
    Take(Room),
    /// Call 4: a read of health, into the room (SHELL 2.8).
    Health(Room),
    /// Call 3: a local link's message.
    Sub {
        /// The local link.
        link: u32,
        /// The message.
        message: Vec<u8>,
    },
    /// Call 6: a read into the room.
    Read {
        /// The resource's number.
        resource: u64,
        /// The read's form.
        form: u8,
        /// Its operands.
        operands: Vec<u8>,
        /// The room.
        room: Room,
    },
    /// Call 7: listening on or off.
    Listen {
        /// The resource's number.
        resource: u64,
        /// On or off.
        on: bool,
        /// The fields listened to.
        fields: Vec<u8>,
    },
    /// Call 8: an open.
    Open {
        /// The resource's name.
        name: String,
        /// Its options.
        options: Vec<u8>,
    },
    /// Call 8: a close.
    Close {
        /// The resource's number.
        resource: u64,
    },
    /// Call 8: a close of a table that was dropped.
    Dropped {
        /// The resource's number.
        resource: u64,
    },
    /// A fresh point.
    Fresh {
        /// The resource's number.
        resource: u64,
    },
    /// Call 10: questions of steps, what is said into the room.
    Step {
        /// The resource's number.
        resource: u64,
        /// The group.
        group: u16,
        /// The questions.
        asks: Vec<u8>,
        /// The room.
        room: Room,
    },
}

impl Call {
    /// The call a line event is, one that fills a buffer into `room`; none
    /// for an event that is no call of the line's (a drain among them).
    #[must_use]
    pub fn of(e: &Event<'_>, room: Room) -> Option<Call> {
        Some(match *e {
            Event::HandIn(b) => Call::HandIn(b.to_vec()),
            Event::Take { .. } => Call::Take(room),
            Event::Health { .. } => Call::Health(room),
            Event::Sub { link, message } => Call::Sub { link, message: message.to_vec() },
            Event::Read { resource, form, operands, .. } => {
                Call::Read { resource, form, operands: operands.to_vec(), room }
            }
            Event::Listen { resource, on, fields } => Call::Listen { resource, on, fields: fields.to_vec() },
            Event::Open { name, options } => Call::Open { name: name.into(), options: options.to_vec() },
            Event::Close { resource } => Call::Close { resource },
            Event::Dropped { resource } => Call::Dropped { resource },
            Event::Fresh { resource } => Call::Fresh { resource },
            Event::Step { resource, group, asks, .. } => Call::Step { resource, group, asks: asks.to_vec(), room },
            _ => return None,
        })
    }

    /// The call as SHAPES 10.1 draws it: its number and its input.
    #[must_use]
    pub fn drawn(&self) -> (u8, Vec<u8>) {
        let asked = |r: &Room| r.asked() as u64;
        let e = match self {
            Call::HandIn(b) => Event::HandIn(b),
            Call::Take(r) => Event::Take { room: asked(r) },
            Call::Health(r) => Event::Health { room: asked(r) },
            Call::Sub { link, message } => Event::Sub { link: *link, message },
            Call::Read { resource, form, operands, room } => {
                Event::Read { resource: *resource, room: asked(room), form: *form, operands }
            }
            Call::Listen { resource, on, fields } => Event::Listen { resource: *resource, on: *on, fields },
            Call::Open { name, options } => Event::Open { name, options },
            Call::Close { resource } => Event::Close { resource: *resource },
            Call::Dropped { resource } => Event::Dropped { resource: *resource },
            Call::Fresh { resource } => Event::Fresh { resource: *resource },
            Call::Step { resource, group, asks, room } => {
                Event::Step { resource: *resource, group: *group, room: asked(room), asks }
            }
        };
        let mut input = Vec::new();
        put_body(&mut input, &e);
        (kind_call(e.kind()).expect("io: a line call's event is of a line kind"), input)
    }

    /// The call as Node takes it, filling the room it lent.
    pub(super) fn line(&mut self) -> LineCall<'_> {
        match self {
            Call::HandIn(bytes) => LineCall::HandIn(bytes),
            Call::Take(room) => LineCall::Take(room.bytes_mut()),
            Call::Health(room) => LineCall::Health(room.bytes_mut()),
            Call::Sub { link, message } => LineCall::Sub { link: *link, message },
            Call::Read { resource, form, operands, room } => {
                LineCall::Read { resource: *resource, form: *form, operands, buf: room.bytes_mut() }
            }
            Call::Listen { resource, on, fields } => LineCall::Listen { resource: *resource, on: *on, fields },
            Call::Open { name, options } => LineCall::Open { name, options },
            Call::Close { resource } => LineCall::Close { resource: *resource },
            Call::Dropped { resource } => LineCall::Dropped { resource: *resource },
            Call::Fresh { resource } => LineCall::Fresh { resource: *resource },
            Call::Step { resource, group, asks, room } => {
                LineCall::Step { resource: *resource, group: *group, asks, buf: room.bytes_mut() }
            }
        }
    }

    /// What the call lent: its room, its bytes, or for a read and a step's
    /// questions both.
    #[must_use]
    pub fn back(self) -> (Option<Room>, Vec<u8>) {
        match self {
            Call::Take(room) | Call::Health(room) => (Some(room), Vec::new()),
            Call::Read { operands: own, room, .. } | Call::Step { asks: own, room, .. } => (Some(room), own),
            Call::HandIn(b)
            | Call::Sub { message: b, .. }
            | Call::Listen { fields: b, .. }
            | Call::Open { options: b, .. } => (None, b),
            Call::Close { .. } | Call::Dropped { .. } | Call::Fresh { .. } => (None, Vec::new()),
        }
    }
}

/// A line call's answer: what Node gave for it (`NodeOut.line`) and what
/// the call lent ([`Call::back`]).
#[derive(Debug, Default)]
pub struct Answer {
    /// Node's word for the call: for a take or a read, the bytes filled.
    pub line: u64,
    /// A take's, a read's or a read of health's room, back, filled from its
    /// first byte.
    pub room: Option<Room>,
    /// Any other call's bytes, back, and a read's operands.
    pub buf: Vec<u8>,
    /// The kernel thread that answered.
    pub thread: u64,
}

/// What a kernel thread's line queue holds (spec/SHELL.md 2.15). Under
/// `one`, line calls alone.
#[derive(Debug)]
pub enum Lined {
    /// A line call, or under `group` a thread's part of one: answered on
    /// the line's answers.
    Call(Posted),
    /// A hand-off's kind 23 body: from the hub (forms 4, 10, 11 and 25)
    /// or from another kernel thread.
    Hand(Vec<u8>),
    /// The front's records of line calls (kind 24) that come before the
    /// items behind this one, as the hub left them ([`crate::hub::Left`]).
    Records(Vec<u8>),
    /// What a link brought before this thread was made: a link up with
    /// its `HELLO`, a member link's last `PING` frame.
    Arrived(Arrived),
    /// Another kernel thread's line queue, by its number: this thread's
    /// hand-offs to it go there.
    Peer {
        /// Its number.
        thread: u64,
        /// Its line queue.
        lane: Lane<Lined>,
    },
    /// A resource's two groups' threads, by its number.
    Route {
        /// The resource's number.
        resource: u64,
        /// Group 0's thread and group 1's.
        threads: [u64; 2],
        /// Whether its name is the first the life opened: its state is
        /// published (spec/SHELL.md 2.15).
        first: bool,
    },
    /// A closed resource out of the table, behind its form 10's close
    /// (spec/SHELL.md 2.15).
    Unroute {
        /// The resource's number.
        resource: u64,
    },
}

/// A line call and the thread to unpark with its answer.
#[derive(Debug)]
pub struct Posted {
    /// The call.
    pub call: Call,
    /// The thread that waits for its answer; none under `group` for a part
    /// of a call no answer of which is read (spec/SHELL.md 2.15).
    pub from: Option<Thread>,
}
