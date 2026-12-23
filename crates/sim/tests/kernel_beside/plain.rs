//! One copy of the group as the plain model keeps it: the model, the log
//! the copy holds, and its counts.

use sim::lead::{
    slot_of, AnswerOut, Ask, AskBody, Bytes, Change, EndItem, Guard, HandIn, HandOutcome, Judged, LogEntry, PathTally,
    TableItem, Verdict, Version, GROUPS,
};
use sim::lead_plain::Plain;

/// The one group the runs use.
const GROUP: u32 = 1;

/// `absent-row` (SHAPES 11.7).
const ABSENT_ROW: u8 = 15;

/// A row as applied: its key's bytes, its version, its value's bytes.
pub type Row = (Vec<u8>, Version, Vec<u8>);

/// The kernel's twin for one copy. Each copy has a model of its own, so the
/// model's applied state is that copy's.
pub struct PlainCopy {
    p: Plain,
    server: u32,
    /// The term it leads in.
    term: Option<u64>,
    /// The log the copy holds, from entry 1.
    pub log: Vec<LogEntry>,
    /// The batch it sealed and has not appended or lost.
    sealed: Option<Vec<u8>>,
    commit: u64,
    /// What the copy counted, as the kernel's tally does.
    pub counts: PathTally,
}

impl PlainCopy {
    /// With `retry` a later ask of a writer behind its live call is refused.
    pub fn new(server: u32, retry: bool) -> PlainCopy {
        let mut p = Plain::new(GROUPS, Bytes::Shapes);
        p.call_table(false);
        p.retry_behind_calls(retry);
        PlainCopy { p, server, term: None, log: Vec::new(), sealed: None, commit: 0, counts: PathTally::default() }
    }

    pub fn applied(&self) -> u64 {
        self.p.applied(GROUP)
    }

    /// The last index of its log.
    pub fn last(&self) -> u64 {
        self.log.last().map_or(0, |e| e.index)
    }

    /// The log past the applied index.
    pub fn tail(&self) -> Vec<LogEntry> {
        self.log.iter().filter(|e| e.index > self.applied()).cloned().collect()
    }

    /// The log the leader judges on: its tail, and the batch it sealed.
    fn judged_on(&self) -> Vec<LogEntry> {
        let mut tail = self.tail();
        if let (Some(data), Some(term)) = (&self.sealed, self.term) {
            tail.push(LogEntry { index: self.last() + 1, term, data: data.clone() });
        }
        tail
    }

    pub fn judge(&mut self, a: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        let tail = self.judged_on();
        let versions = a.body.key().map(|k| self.p.versions(GROUP, self.server, k, &tail, self.commit));
        let (j, now) = self.p.judge(GROUP, self.server, a, &tail, self.commit);
        match (&a.body, j.verdict) {
            (_, Verdict::Repeat) => {
                self.counts.repeats += 1;
                self.counts.repeats_tail += u64::from(now.is_empty() && self.keeps(a));
            }
            (_, Verdict::Gap) => self.counts.gaps += 1,
            (_, Verdict::Call) => self.counts.calls_taken += 1,
            (AskBody::Write(c), v) if v != Verdict::Retry => self.count(c, v, versions.expect("a write has a key")),
            _ => {}
        }
        out.extend(now);
        j
    }

    /// Whether the log end keeps the answer of ask `a`'s number.
    fn keeps(&mut self, a: &Ask) -> bool {
        let at = slot_of(&a.body.key().expect("an ask judged has a key").partition);
        self.log_end().iter().any(|i| {
            matches!(i, EndItem::Kept { slot, stream, number, .. }
                if (*slot, *stream, *number) == (at, a.stream, a.number))
        })
    }

    /// Counts a write past its stream, judged `v`, whose key had these
    /// versions at the log end and as applied.
    fn count(&mut self, c: &Change, v: Verdict, (end, applied): (Option<Version>, Option<Version>)) {
        let n = &mut self.counts;
        n.end_differs += u64::from(applied.is_some() && end != applied);
        n.overlay_only += u64::from(applied.is_none() && end.is_some());
        n.absent += u64::from(v == Verdict::Refused(ABSENT_ROW));
        n.conflicts += u64::from(matches!(v, Verdict::Conflict(_)));
        n.nothing += u64::from(matches!(v, Verdict::Nothing(_)));
        let none = Version::default();
        let passed = matches!(v, Verdict::Taken(_) | Verdict::Nothing(_));
        n.never_written += u64::from(passed && c.guard == Guard::Version(none) && end.unwrap_or(none) == none);
    }

    /// The hand-in one write at a time, then its outcome.
    pub fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        let (tail, leads) = (self.judged_on(), self.term.is_some());
        let mut js = Vec::new();
        for w in &h.changes {
            let one = HandIn { changes: vec![w.clone()], outcome: HandOutcome::Goes, ..h.clone() };
            let versions = self.p.versions(GROUP, self.server, &w.1.key, &tail, self.commit);
            let (j, now) = self.p.hand_in(GROUP, self.server, leads, &one, &tail, self.commit);
            match j[0].verdict {
                Verdict::Dropped => self.counts.hands_dropped += 1,
                v => self.count(&w.1, v, versions),
            }
            js.extend(j);
            out.extend(now);
        }
        let end = HandIn { changes: Vec::new(), ..h.clone() };
        out.extend(self.p.hand_in(GROUP, self.server, leads, &end, &tail, self.commit).1);
        js
    }

    pub fn seal(&mut self, clock: u64) -> Option<Vec<u8>> {
        let term = self.term.expect("a copy that seals leads");
        self.sealed = self.p.batch(GROUP, self.server, term, clock);
        self.sealed.clone()
    }

    /// The batch sealed is the log's next entry. Gives its index.
    pub fn append(&mut self) -> u64 {
        let index = self.last() + 1;
        let data = self.sealed.take().expect("a sealed batch");
        self.log.push(LogEntry { index, term: self.term.expect("it leads"), data });
        self.p.appended(GROUP, self.server, index);
        index
    }

    pub fn dropped(&mut self, target: Option<u32>) -> Vec<AnswerOut> {
        self.sealed = None;
        self.p.dropped(GROUP, self.server, target)
    }

    pub fn committed(&mut self, c: u64) -> Vec<AnswerOut> {
        self.commit = c;
        self.p.committed(GROUP, self.server, c)
    }

    pub fn apply(&mut self, e: &LogEntry) {
        if self.p.apply(GROUP, e.index, &e.data).is_some() {
            // A leader applies what it sealed itself from its judge's parts.
            self.counts.from_parts += u64::from(self.term == Some(e.term));
            self.counts.earlier_from_bytes += u64::from(self.term.is_some_and(|t| t != e.term));
        }
    }

    /// The copy leads in `term`: its log takes the term's empty entry.
    pub fn gained(&mut self, term: u64) {
        self.term = Some(term);
        self.log.push(LogEntry { index: self.last() + 1, term, data: Vec::new() });
    }

    pub fn lost(&mut self) -> Vec<AnswerOut> {
        self.term = None;
        self.sealed = None;
        self.p.lost(GROUP, self.server)
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        self.p.rows(GROUP, &mut |k, v, b| rows.push((k.to_vec(), v, b.to_vec())));
        rows.sort();
        rows
    }

    pub fn table(&self) -> Vec<TableItem> {
        let mut items = Vec::new();
        self.p.table(GROUP, &mut |i| items.push(i));
        items.sort();
        items
    }

    /// The log end the leader judges its next ask on.
    pub fn log_end(&mut self) -> Vec<EndItem> {
        let (tail, mut items) = (self.judged_on(), Vec::new());
        self.p.log_end(GROUP, self.server, &tail, self.commit, &mut |i| items.push(i));
        items.sort();
        items
    }
}
