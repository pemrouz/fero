//! The `Port` type: the kernel thread's two ends of its queues, with no
//! call that waits (spec/SHELL.md 2.1).
//!
//! The kernel thread never waits on a send, and nothing it is owed waits to
//! reach it. So its end of a queue out, [`PortOut`], has `try_send` alone:
//! a send that finds the queue full goes to the queue's **outbox**, a list
//! kept in order, and every later send goes behind it, so nothing is
//! dropped or passed. Each item has a weight in bytes, and the outbox's
//! weight against its cap says when the kernel thread pauses its ask inbox
//! (past the cap) and when it reads it again (at half the cap or under).
//! Its end of a queue in, [`PortIn`], has `try_recv` alone. A blocking send
//! or receive does not compile through either, and `io`'s wall bans the
//! channel's own types in the kernel thread's files, so they reach their
//! queues only through here.
//!
//! A thread that takes from a queue out parks when it has nothing; a send
//! unparks it, and a park after an unpark returns at once, so no wake is
//! lost.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::Thread;

/// The thread at the other end hung up: it stopped or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone;

/// An item's size in bytes, for an outbox's cap.
pub trait Weigh {
    /// The bytes this item holds.
    fn weight(&self) -> usize;
}

impl Weigh for Vec<u8> {
    fn weight(&self) -> usize {
        self.len()
    }
}

/// The kernel thread's end of a bounded queue out, with its outbox.
#[derive(Debug)]
pub struct PortOut<T> {
    tx: SyncSender<T>,
    outbox: VecDeque<T>,
    /// The outbox's weight, in bytes.
    held: usize,
    /// The outbox's cap, in bytes.
    cap: usize,
    /// The thread that takes from the queue, unparked after each send.
    taker: Option<Thread>,
}

impl<T: Weigh> PortOut<T> {
    /// The sending end `tx` of a bounded queue, an outbox of `cap` bytes,
    /// and the thread to unpark after a send, if any.
    #[must_use]
    pub fn new(tx: SyncSender<T>, cap: usize, taker: Option<Thread>) -> Self {
        PortOut { tx, outbox: VecDeque::new(), held: 0, cap, taker }
    }

    /// Sends `item` without waiting: the outbox goes first, in order, and
    /// what the queue has no room for waits in the outbox.
    ///
    /// # Errors
    /// [`Gone`] when the taking thread hung up.
    pub fn try_send(&mut self, item: T) -> Result<(), Gone> {
        if self.flush()? {
            match self.tx.try_send(item) {
                Ok(()) => {
                    self.wake();
                    return Ok(());
                }
                Err(TrySendError::Full(back)) => self.hold(back),
                Err(TrySendError::Disconnected(_)) => return Err(Gone),
            }
        } else {
            self.hold(item);
        }
        Ok(())
    }

    /// Tries the outbox's items in order, as the loop does on each pass.
    /// True when the outbox is empty.
    ///
    /// # Errors
    /// [`Gone`] when the taking thread hung up.
    pub fn flush(&mut self) -> Result<bool, Gone> {
        let mut sent = false;
        while let Some(first) = self.outbox.pop_front() {
            let w = first.weight();
            match self.tx.try_send(first) {
                Ok(()) => {
                    self.held -= w;
                    sent = true;
                }
                Err(TrySendError::Full(back)) => {
                    self.outbox.push_front(back);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => return Err(Gone),
            }
        }
        if sent {
            self.wake();
        }
        Ok(self.outbox.is_empty())
    }

    /// How many items wait in the outbox.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.outbox.len()
    }

    /// The outbox's weight in bytes.
    #[must_use]
    pub fn held(&self) -> usize {
        self.held
    }

    /// The outbox is past its cap: the kernel thread stops reading its ask
    /// inbox (SHELL 2.1, back-pressure).
    #[must_use]
    pub fn over(&self) -> bool {
        self.held > self.cap
    }

    /// The outbox is at half its cap or under: the ask inbox may be read
    /// again, once every outbox is.
    #[must_use]
    pub fn under_half(&self) -> bool {
        self.held <= self.cap / 2
    }

    fn hold(&mut self, item: T) {
        self.held += item.weight();
        self.outbox.push_back(item);
    }

    fn wake(&self) {
        if let Some(t) = &self.taker {
            t.unpark();
        }
    }
}

/// The kernel thread's end of a queue in.
#[derive(Debug)]
pub struct PortIn<T> {
    rx: Receiver<T>,
}

impl<T> PortIn<T> {
    /// The receiving end of a queue, bounded or not.
    #[must_use]
    pub fn new(rx: Receiver<T>) -> Self {
        PortIn { rx }
    }

    /// The next item, if one waits; never waits for one.
    ///
    /// # Errors
    /// [`Gone`] when every sender hung up and nothing is left.
    pub fn try_recv(&self) -> Result<Option<T>, Gone> {
        match self.rx.try_recv() {
            Ok(item) => Ok(Some(item)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Gone),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, sync_channel};
    use std::time::Duration;

    fn item(n: u8, w: usize) -> Vec<u8> {
        vec![n; w]
    }

    #[test]
    fn a_full_queue_holds_items_in_order() {
        let (tx, rx) = sync_channel(2);
        let mut out = PortOut::new(tx, 100, None);
        for n in 0..5 {
            out.try_send(item(n, 10)).unwrap();
        }
        assert_eq!((out.waiting(), out.held()), (3, 30));
        let inq = PortIn::new(rx);
        assert_eq!(inq.try_recv().unwrap(), Some(item(0, 10)));
        // A newer send waits behind the outbox, never in front of it.
        out.try_send(item(5, 10)).unwrap();
        assert_eq!(out.waiting(), 3);
        let mut got = Vec::new();
        loop {
            while let Some(i) = inq.try_recv().unwrap() {
                got.push(i[0]);
            }
            if out.flush().unwrap() {
                break;
            }
        }
        while let Some(i) = inq.try_recv().unwrap() {
            got.push(i[0]);
        }
        assert_eq!(got, [1, 2, 3, 4, 5]);
        assert_eq!((out.waiting(), out.held()), (0, 0));
    }

    #[test]
    fn the_cap_and_its_half_are_in_bytes() {
        let (tx, rx) = sync_channel(0);
        let mut out = PortOut::new(tx, 100, None);
        out.try_send(item(0, 60)).unwrap();
        assert!(!out.over() && !out.under_half());
        out.try_send(item(1, 41)).unwrap();
        assert!(out.over());
        drop(rx);
        assert_eq!(out.flush(), Err(Gone));
    }

    #[test]
    fn a_hung_up_end_is_gone() {
        let (tx, rx) = sync_channel::<Vec<u8>>(1);
        drop(rx);
        let mut out = PortOut::new(tx, 10, None);
        assert_eq!(out.try_send(item(0, 1)), Err(Gone));
        let (tx, rx) = channel::<u8>();
        let inq = PortIn::new(rx);
        assert_eq!(inq.try_recv(), Ok(None));
        tx.send(7).unwrap();
        drop(tx);
        assert_eq!(inq.try_recv(), Ok(Some(7)));
        assert_eq!(inq.try_recv(), Err(Gone));
    }

    #[test]
    fn a_send_unparks_the_taker() {
        let (tx, rx) = sync_channel::<Vec<u8>>(4);
        let taker = std::thread::spawn(move || {
            let inq = PortIn::new(rx);
            // Parks until the send's unpark; a park cut short by a spurious
            // wake looks again, up to a bound so a lost wake fails the test.
            for _ in 0..200 {
                if let Some(i) = inq.try_recv().unwrap() {
                    return i;
                }
                std::thread::park_timeout(Duration::from_millis(50));
            }
            Vec::new()
        });
        let mut out = PortOut::new(tx, 10, Some(taker.thread().clone()));
        out.try_send(item(9, 3)).unwrap();
        assert_eq!(taker.join().unwrap(), item(9, 3));
    }
}
