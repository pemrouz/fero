//! What the link messages' tests share: a message read, then written again
//! from what the read gave.

#![allow(dead_code)]

use wire::answer::{self, put_granted, Grant};
use wire::ask::{self, begin_ask, put_call, put_item, AskHead};
use wire::change::Step;
use wire::cursor::Place;
use wire::flow::{
    self, begin_delta, begin_snap, end_snap, put_credit, put_cut_row, put_end, put_log_read, put_piece, put_row,
    put_run, put_sub, put_whole, At, Until, SUB_PAST, SUB_WORD,
};
use wire::frame::{
    end_message, ANSWER, APPEND, APPENDED, ASK, CREDIT, DELTA, END, HELLO, PING, SNAP, SUB, TIMEOUT_NOW, VOTE, VOTED,
};
use wire::link::{self, put_hello, put_ping};
use wire::num::len64;
use wire::raft::{self, begin_append, end_append, put_appended, put_entry, put_timeout_now, put_vote, put_voted, Raft};
use wire::{Keys, Reader, Refused};

/// Reads one whole message and writes it again from what the read gave.
pub fn again(bytes: &[u8]) -> Result<Vec<u8>, Refused> {
    let mut r = Reader::new(bytes);
    let msg = r.message()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    let mut keys = Keys::new();
    let mut out = Vec::new();
    match msg.verb {
        HELLO => put_hello(&mut out, &link::hello(msg.body)?)?,
        PING => put_ping(&mut out, link::ping(msg.flags, msg.body)?)?,
        ASK => {
            let a = ask::ask(msg.flags, msg.body, &mut keys)?;
            let mut path = Vec::new();
            path.extend_from_slice(a.rows.bytes());
            path.extend_from_slice(a.path.bytes());
            let head = AskHead {
                ask: a.ask,
                kind: a.kind,
                resource: a.resource,
                check: a.check,
                stream: a.stream,
                number: a.number,
                floor: a.floor,
                copy: a.copy,
                call_id: a.call_id,
                time_left: a.time_left,
                before: a.before,
                stage: a.stage,
                path: &path,
                count: a.count,
            };
            let at = begin_ask(&mut out, &head);
            if let Some(item) = a.item {
                put_item(&mut out, &item);
            }
            if let Some(call) = a.call {
                put_call(&mut out, call.method, call.arg);
            }
            end_message(&mut out, at, 0)?;
        }
        ANSWER => {
            let (a, grant) = answer::granted(msg.flags, msg.body, &mut keys)?;
            put_granted(&mut out, &a, grant.map(Grant::new).as_ref())?;
        }
        SUB => {
            let s = flow::sub(msg.flags, msg.body)?;
            let cursor: Vec<_> = s.cursor.collect();
            let from = s.at.map_or(At::Slots(&cursor[..]), At::Entry);
            let key: Option<Vec<Step<'_>>> = s.key.map(Iterator::collect);
            match s.log {
                Some(l) => {
                    let l = l.read()?;
                    let (rows, path): (Vec<_>, Vec<_>) = (l.rows.collect(), l.path.collect());
                    let place: Vec<_> = match l.end {
                        Until::Place(At::Slots(p)) => p.collect(),
                        _ => Vec::new(),
                    };
                    let end = match l.end {
                        Until::Never => Until::Never,
                        Until::Place(At::Slots(_)) => Until::Place(At::Slots(&place[..])),
                        Until::Place(At::Entry(p)) => Until::Place(At::Entry(p)),
                        Until::Version(v) => Until::Version(v),
                        Until::Time(t) => Until::Time(t),
                    };
                    put_log_read(&mut out, s.sub, &s.resource, s.group, from, (&rows, &path), l.start, end)?;
                }
                None if s.at.is_some() => {
                    s.at.map_or(Ok(()), |at| put_whole(&mut out, s.sub, &s.resource, s.group, at))?;
                }
                None => put_sub(&mut out, s.sub, &s.resource, s.selector, s.mode, s.group, &cursor, key.as_deref())?,
            }
            // Its writers put none: the client's codec is the one that asks.
            out[1] |= u8::from(s.fresh) | if s.word { SUB_WORD } else { 0 } | if s.past { SUB_PAST } else { 0 };
        }
        SNAP => {
            let s = flow::snap(msg.flags, msg.body, &mut keys)?;
            let place: Vec<_> = s.place.map(Iterator::collect).unwrap_or_default();
            let part = msg.flags & !flow::SNAP_AT;
            let at = begin_snap(&mut out, s.sub, part, s.at, &place);
            if let Some(piece) = s.piece {
                put_piece(&mut out, piece);
            }
            let mut rows = 0;
            for row in s.rows {
                match row.whole {
                    Some(whole) => put_cut_row(&mut out, row.key.bytes(), row.version, whole, row.value),
                    None => put_row(&mut out, row.key.bytes(), row.version, row.value),
                }
                rows += 1;
            }
            end_snap(&mut out, at, rows)?;
        }
        DELTA => {
            let d = flow::delta(msg.flags, msg.body, &mut keys)?;
            let touched: Vec<_> = d.touched.collect();
            let runs: Vec<_> = d.runs.collect();
            let at = begin_delta(&mut out, d.sub, d.whole, &touched, len64(&runs));
            let mut before = 0;
            for run in runs {
                put_run(&mut out, run.time_step, run.count, d.whole.then_some(run.index - before));
                before = run.index;
                assert_eq!(len64(&run.records().collect::<Vec<_>>()), run.count);
                out.extend_from_slice(run.bytes);
            }
            end_message(&mut out, at, 0)?;
        }
        END => {
            let e = flow::end(msg.flags, msg.body)?;
            let earliest: Option<Vec<_>> = e.earliest.map(Iterator::collect);
            let earliest = earliest.as_deref().map(At::Slots).or(e.at.map(|at| At::Entry(Place { at, count: 0 })));
            put_end(&mut out, e.sub, e.code, e.moved_to, earliest)?;
        }
        CREDIT => {
            let (sub, bytes) = flow::sub_credit(msg.body)?;
            put_credit(&mut out, sub, bytes)?;
        }
        VOTE | VOTED | APPEND | APPENDED | TIMEOUT_NOW => raft_again(&mut out, msg.verb, msg.flags, msg.body)?,
        other => panic!("the walk let verb {other:#04x} through"),
    }
    Ok(out)
}

/// A Raft message's body read under the bound of a peer's frame, then
/// written again from what the read gave; each entry's index checked
/// against its place.
pub fn raft_again(out: &mut Vec<u8>, verb: u8, flags: u8, body: &[u8]) -> Result<(), Refused> {
    match raft::read(verb, flags, body, raft::MOST)? {
        Raft::Vote(v) => put_vote(out, &v)?,
        Raft::Voted(v) => put_voted(out, &v)?,
        Raft::Appended(a) => put_appended(out, &a)?,
        Raft::TimeoutNow(t) => put_timeout_now(out, &t)?,
        Raft::Append(a) => {
            let at = begin_append(out, &a.fields, a.count());
            let mut n = 0;
            for e in a.entries() {
                n += 1;
                assert_eq!(e.index, a.fields.prev_index + n, "an entry's index is the previous index plus its place");
                put_entry(out, e.term, e.data);
            }
            assert_eq!(n, a.count(), "the walk gives every entry the read took");
            end_append(out, at, &a.fields)?;
        }
    }
    Ok(())
}
