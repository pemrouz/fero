//! The word (V5-116; SHAPES 7.6): a live link that resumes from its place
//! with `SUB`'s flag bit 2 gets one `DELTA` of nothing once all past that
//! place has gone, so a client that shows rows it kept knows when they are
//! all the server has.

use flow::{Dials, Input};

use super::rows::{seqs_of, u1};
use super::{
    apply, held, hold, kinds, links, links_with, load, picture, pieces_of, same, seal, sealed, slot, step, sub,
    sub_with, Msg, SubArgs, Table, L1, T,
};
use wire::flow::PARTITION;

pub const ROWS: Table = &[
    ("a_resume_with_nothing_new_gets_the_word_alone", a_resume_with_nothing_new_gets_the_word_alone),
    ("the_word_goes_after_all_a_resume_was_owed", the_word_goes_after_all_a_resume_was_owed),
    ("a_picture_is_its_own_word", a_picture_is_its_own_word),
    ("a_paused_links_word_waits_for_its_go", a_paused_links_word_waits_for_its_go),
];

/// The word on subscription 1.
fn word() -> Msg {
    Msg::Delta { sub: 1, touched: Vec::new(), runs: Vec::new(), at: Vec::new() }
}

/// A whole's or a partition's resume past the entry `from`, that asks the
/// word.
fn resume(l: &mut flow::Links, whole: bool, from: u64) -> flow::Effects {
    let cursor = [(slot("u1"), from)];
    let a = if whole {
        SubArgs { at: Some(from), word: true, ..SubArgs::default() }
    } else {
        SubArgs { selector: PARTITION, cursor: &cursor, key: Some("u1"), word: true, ..SubArgs::default() }
    };
    sub_with(l, L1, a)
}

/// With nothing past its place, a resume that asks gets the word at the
/// next seal, once, and the link holds nothing of it after; one that does
/// not ask gets nothing. The next batch goes as a run.
fn a_resume_with_nothing_new_gets_the_word_alone() -> Result<(), String> {
    for whole in [true, false] {
        let mut l = links();
        load(&mut l, &[(slot("u1"), 0)]);
        apply(&mut l, &u1(1, T));
        same("a resume asks nothing of Node", kinds(&resume(&mut l, whole, 1)), Vec::<&str>::new())?;
        same("the word alone", sealed(&mut l, L1)?, vec![word()])?;
        // Its 9 bytes: a message's head, the sub number, no slot and no run.
        step(&mut l, Input::Sent { link: L1, bytes: 9 });
        same("counted as any message is", l.waiting(L1), 0)?;
        hold(pieces_of(&seal(&mut l), L1).is_none(), "once")?;
        apply(&mut l, &u1(2, T));
        same("then its runs", seqs_of(&sealed(&mut l, L1)?, 1), vec![2])?;
        hold(pieces_of(&seal(&mut l), L1).is_none(), "and no word after them")?;
    }
    let mut l = links();
    load(&mut l, &[(slot("u1"), 0)]);
    apply(&mut l, &u1(1, T));
    sub(&mut l, L1, 1, Some(1));
    hold(pieces_of(&seal(&mut l), L1).is_none(), "a resume that asks no word gets none")
}

/// Owed more than one frame takes, the word goes after the last run,
/// whatever the seals between, and a batch applied meanwhile goes before
/// it.
fn the_word_goes_after_all_a_resume_was_owed() -> Result<(), String> {
    for whole in [true, false] {
        let mut l = links_with(Dials { frame_budget: 40, ..Dials::default() });
        load(&mut l, &[(slot("u1"), 0)]);
        for seq in 1..=9 {
            apply(&mut l, &u1(seq, T));
        }
        resume(&mut l, whole, 1);
        let mut msgs = sealed(&mut l, L1)?;
        hold(!msgs.contains(&word()), "the first frame does not hold them all")?;
        apply(&mut l, &u1(10, T));
        for _ in 0..20 {
            if !msgs.contains(&word()) {
                msgs.extend(sealed(&mut l, L1)?);
            }
        }
        same("every run", seqs_of(&msgs, 1), (2..=10).collect::<Vec<_>>())?;
        same("then the word", msgs.last().cloned(), Some(word()))?;
        same("once", msgs.iter().filter(|m| **m == word()).count(), 1)?;
        hold(pieces_of(&seal(&mut l), L1).is_none(), "and nothing after it")?;
    }
    Ok(())
}

/// Below the ring a resume gets a picture, which says all the word would:
/// none follows it.
fn a_picture_is_its_own_word() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: held(&u1(1, T)), ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0)]);
    for seq in 1..=4 {
        apply(&mut l, &u1(seq, T));
    }
    same("a picture", kinds(&resume(&mut l, false, 1)), vec!["picture"])?;
    picture(&mut l, L1, 1, &[("u1", 4, 4)])?;
    hold(!sealed(&mut l, L1)?.contains(&word()), "the picture alone")?;
    hold(pieces_of(&seal(&mut l), L1).is_none(), "and nothing after it")
}

/// A paused link is framed nothing, the word neither; it goes at form 14.
fn a_paused_links_word_waits_for_its_go() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 0)]);
    apply(&mut l, &u1(1, T));
    step(&mut l, Input::Paused { link: L1 });
    resume(&mut l, true, 1);
    hold(pieces_of(&seal(&mut l), L1).is_none(), "nothing while paused")?;
    step(&mut l, Input::Go { link: L1 });
    same("the word", sealed(&mut l, L1)?, vec![word()])
}
