//! What the link messages' tests share: a message read, then written again
//! from what the read gave.

#![allow(dead_code)]

use wire::answer::{self, put_answer};
use wire::ask::{self, begin_ask, put_call, put_item, AskHead};
use wire::change::Step;
use wire::flow::{
    self, begin_delta, begin_part, end_snap, put_cut_row, put_end, put_piece, put_row, put_run, put_sub, SnapPart,
};
use wire::frame::{end_message, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::{self, put_hello, put_ping};
use wire::num::len64;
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
        ANSWER => put_answer(&mut out, &answer::answer(msg.flags, msg.body, &mut keys)?)?,
        SUB => {
            let s = flow::sub(msg.body)?;
            let cursor: Vec<_> = s.cursor.collect();
            let key: Option<Vec<Step<'_>>> = s.key.map(Iterator::collect);
            put_sub(&mut out, s.sub, &s.resource, s.selector, s.mode, s.group, &cursor, key.as_deref())?;
        }
        SNAP => {
            let s = flow::snap(msg.flags, msg.body, &mut keys)?;
            let place: Vec<_> = s.place.map(Iterator::collect).unwrap_or_default();
            let part = SnapPart { first: s.first, last: s.last, cut: s.cut, piece: s.piece.is_some() };
            let at = begin_part(&mut out, s.sub, part, &place);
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
            let d = flow::delta(msg.body, &mut keys)?;
            let touched: Vec<_> = d.touched.collect();
            let runs: Vec<_> = d.runs.collect();
            let at = begin_delta(&mut out, d.sub, &touched, len64(&runs));
            for run in runs {
                put_run(&mut out, run.time_step, run.count);
                assert_eq!(len64(&run.records().collect::<Vec<_>>()), run.count);
                out.extend_from_slice(run.bytes);
            }
            end_message(&mut out, at, 0)?;
        }
        END => {
            let e = flow::end(msg.body)?;
            let earliest: Option<Vec<_>> = e.earliest.map(Iterator::collect);
            put_end(&mut out, e.sub, e.code, e.moved_to, earliest.as_deref())?;
        }
        other => panic!("the walk let verb {other:#04x} through"),
    }
    Ok(out)
}
