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
//! A thread that takes from a queue out parks when it has nothing, or
//! waits in its readiness loop (a link thread, spec/SHELL.md 2.7); a send
//! unparks it or wakes its loop ([`Taker`]). A park after an unpark returns
//! at once, and a loop's wait after a wake too, so no wake is lost.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread::{JoinHandle, Thread};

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

/// The thread that takes from a queue out, and how a send tells it.
#[derive(Clone, Debug)]
pub enum Taker {
    /// A thread that parks: a send unparks it.
    Park(Thread),
    /// A link thread, which waits in its readiness loop: a send wakes the
    /// loop.
    Poll(Arc<mio::Waker>),
}

impl Taker {
    /// Tells the thread something came.
    pub fn wake(&self) {
        match self {
            Taker::Park(t) => t.unpark(),
            // A wake that fails leaves the loop to its next deadline; the
            // thread is stopping or gone.
            Taker::Poll(w) => {
                let _ = w.wake();
            }
        }
    }
}

/// Ends a thread that parks when it has nothing to take, once it has been
/// told to stop: wakes it and waits for it. One that panicked has nothing
/// left to stop.
pub(crate) fn finish(thread: Option<JoinHandle<()>>) {
    if let Some(t) = thread {
        t.thread().unpark();
        let _ = t.join();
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
    /// The thread that takes from the queue, told after each send.
    taker: Option<Taker>,
}

impl<T: Weigh> PortOut<T> {
    /// The sending end `tx` of a bounded queue, an outbox of `cap` bytes,
    /// and the thread to tell after a send, if any.
    #[must_use]
    pub fn new(tx: SyncSender<T>, cap: usize, taker: Option<Taker>) -> Self {
        PortOut { tx, outbox: VecDeque::new(), held: 0, cap, taker }
    }

    /// Another end of the same queue, with an outbox of its own of the
    /// same cap: a second kernel thread's (spec/SHELL.md 2.15).
    #[must_use]
    pub fn another(&self) -> Self {
        PortOut { tx: self.tx.clone(), outbox: VecDeque::new(), held: 0, cap: self.cap, taker: self.taker.clone() }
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
            t.wake();
        }
    }
}

/// How a thread that sends to the kernel thread tells it (SHELL 2.2): each
/// item sent is counted, then the kernel thread is unparked. The count
/// lets the kernel thread see, before it parks, that an item is on its
/// way, and count an item whose wake came late (the counted block,
/// 5.5). A bell is made before the kernel thread, so the threads that send
/// to it can start first, and bound to it once it runs; until then a wake
/// tells no one, and the kernel thread reads its queues on its first pass.
#[derive(Clone, Debug)]
pub struct Bell {
    thread: Arc<OnceLock<Thread>>,
    sent: Arc<AtomicU64>,
    /// The count of items sent as the last wake read it: every item
    /// counted up to it has had its wake.
    woken: Arc<AtomicU64>,
    /// While the kernel thread parks: when the first item was counted and
    /// when the first wake came, in steady nanoseconds ([`NONE`] for
    /// none), so it sees a block's 10 ms from a count to its wake (SHELL
    /// 2.1). A sender reads the clock only while the thread parks.
    parked: Arc<AtomicBool>,
    first: Arc<AtomicU64>,
    woke: Arc<AtomicU64>,
}

/// No time: no item counted, or no wake given, while the kernel thread
/// parks.
pub const NONE: u64 = u64::MAX;

impl Default for Bell {
    fn default() -> Bell {
        Bell {
            thread: Arc::default(),
            sent: Arc::default(),
            woken: Arc::default(),
            parked: Arc::default(),
            first: Arc::new(AtomicU64::new(NONE)),
            woke: Arc::new(AtomicU64::new(NONE)),
        }
    }
}

impl Bell {
    /// A bell bound to no thread yet.
    #[must_use]
    pub fn new() -> Bell {
        Bell::default()
    }

    /// Whether `other` is this bell: one kernel thread's.
    #[must_use]
    pub fn is(&self, other: &Bell) -> bool {
        Arc::ptr_eq(&self.sent, &other.sent)
    }

    /// Binds the bell to the kernel thread; a second bind changes nothing.
    pub fn bind(&self, thread: Thread) {
        let _ = self.thread.set(thread);
    }

    /// One item was sent: counted, after the send and before the unpark.
    pub fn count(&self) {
        if self.parked.load(Ordering::SeqCst) {
            first_time(&self.first);
        }
        self.sent.fetch_add(1, Ordering::Release);
    }

    /// Unparks the kernel thread, after the items' counts, and marks every
    /// item counted so far woken.
    pub fn wake(&self) {
        self.woken.fetch_max(self.sent.load(Ordering::Acquire), Ordering::AcqRel);
        if self.parked.load(Ordering::SeqCst) {
            first_time(&self.woke);
        }
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
    }

    /// One item sent: counted, then the kernel thread unparked.
    pub fn ring(&self) {
        self.count();
        self.wake();
    }

    /// How many items were sent, all senders together.
    #[must_use]
    pub fn sent(&self) -> u64 {
        self.sent.load(Ordering::Acquire)
    }

    /// How many of the items sent have had their wake: the count the last
    /// wake read.
    #[must_use]
    pub fn woken(&self) -> u64 {
        self.woken.load(Ordering::Acquire)
    }

    /// The kernel thread is about to park: the times start again. It reads
    /// [`Bell::sent`] after this, before it parks.
    pub fn parking(&self) {
        self.first.store(NONE, Ordering::Relaxed);
        self.woke.store(NONE, Ordering::Relaxed);
        self.parked.store(true, Ordering::SeqCst);
    }

    /// The kernel thread's park is over: when the first item was counted
    /// in it and when the first wake came, each [`NONE`] if none was seen.
    /// A count in the park's last instants may give none.
    #[must_use]
    pub fn unparked(&self) -> (u64, u64) {
        self.parked.store(false, Ordering::SeqCst);
        (self.first.load(Ordering::Acquire), self.woke.load(Ordering::Acquire))
    }
}

/// Sets `at` to now if it holds no time yet.
fn first_time(at: &AtomicU64) {
    if at.load(Ordering::Relaxed) == NONE {
        let _ = at.compare_exchange(NONE, crate::clock::steady_ns(), Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// The kernel thread's end of a queue out with no bound, for answers to a
/// thread that waits for them (the line's): a send never waits, and the
/// taker is told after it.
#[derive(Debug)]
pub struct PortBack<T> {
    tx: Sender<T>,
    taker: Option<Taker>,
}

impl<T> PortBack<T> {
    /// The sending end `tx`, and the thread to tell after a send.
    #[must_use]
    pub fn new(tx: Sender<T>, taker: Option<Taker>) -> Self {
        PortBack { tx, taker }
    }

    /// Gives `item` to the taking thread; never waits.
    ///
    /// # Errors
    /// [`Gone`] when the taking thread hung up.
    pub fn give(&self, item: T) -> Result<(), Gone> {
        self.tx.send(item).map_err(|_| Gone)?;
        if let Some(t) = &self.taker {
            t.wake();
        }
        Ok(())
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
        let (tx, rx) = sync_channel(1);
        // The queue is full, so what follows is held.
        tx.try_send(item(9, 1)).unwrap();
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
        let mut out = PortOut::new(tx, 10, Some(Taker::Park(taker.thread().clone())));
        out.try_send(item(9, 3)).unwrap();
        assert_eq!(taker.join().unwrap(), item(9, 3));
    }

    /// SHELL 2.2: a flush that moves the outbox's items into the queue
    /// wakes the taker, which parks on an empty queue 5 s at a time; it has
    /// them within 1 s.
    #[test]
    fn a_flush_that_moves_items_wakes_the_taker() {
        // The clock is read through `clock.rs`, as everywhere in the crate.
        use crate::clock::steady_ns;
        let (tx, rx) = sync_channel::<Vec<u8>>(1);
        let (said, heard) = channel();
        let taker = std::thread::spawn(move || {
            let inq = PortIn::new(rx);
            let mut got = Vec::new();
            let end = steady_ns() + 10_000_000_000;
            while got.len() < 2 && steady_ns() < end {
                match inq.try_recv().unwrap() {
                    Some(i) => {
                        got.push(i);
                        let _ = said.send(());
                    }
                    None => std::thread::park_timeout(Duration::from_secs(5)),
                }
            }
            (got, steady_ns())
        });
        let mut out = PortOut::new(tx, 10, Some(Taker::Park(taker.thread().clone())));
        out.try_send(item(1, 3)).unwrap();
        // The queue holds one: the second waits in the outbox.
        out.try_send(item(2, 3)).unwrap();
        assert_eq!(out.waiting(), 1);
        let asked = steady_ns();
        while heard.try_recv().is_err() {
            assert!(steady_ns() - asked < 5_000_000_000, "the taker did not take the first item");
            std::thread::sleep(Duration::from_millis(1));
        }
        // The taker has the first and parks on the empty queue.
        std::thread::sleep(Duration::from_millis(50));
        let from = steady_ns();
        assert!(out.flush().unwrap(), "the queue had room");
        let (got, at) = taker.join().unwrap();
        assert_eq!(got, [item(1, 3), item(2, 3)]);
        let took = Duration::from_nanos(at.saturating_sub(from));
        assert!(took < Duration::from_secs(1), "the moved item came {took:?} after the flush");
    }
}

/// A kernel thread's line queue, from any thread (spec/SHELL.md 2.15): a
/// queue with no bound, each item counted on the kernel thread's bell,
/// then the thread unparked. The hub on the calling thread and the other
/// kernel threads each hold one.
#[derive(Debug)]
pub struct Lane<T> {
    tx: Sender<T>,
    bell: Bell,
}

impl<T> Clone for Lane<T> {
    fn clone(&self) -> Self {
        Lane { tx: self.tx.clone(), bell: self.bell.clone() }
    }
}

impl<T> Lane<T> {
    /// The sending end `tx` of the queue `bell`'s thread takes from.
    #[must_use]
    pub fn new(tx: Sender<T>, bell: Bell) -> Self {
        Lane { tx, bell }
    }

    /// Gives `item` to the kernel thread and rings its bell; never waits.
    ///
    /// # Errors
    /// [`Gone`] when the kernel thread hung up.
    pub fn give(&self, item: T) -> Result<(), Gone> {
        self.tx.send(item).map_err(|_| Gone)?;
        self.bell.ring();
        Ok(())
    }

    /// Unparks the kernel thread with nothing sent: a stop's.
    pub fn ring(&self) {
        self.bell.wake();
    }
}
