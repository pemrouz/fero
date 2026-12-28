# Question 31. Put in the smaller tape, which lifts PERF-09 by 11 % but read worse on PERF-08?

**Answered 2026-12-28 (see the end); open from 2026-12-28.** Yours under V5-40: a looser reading of a rule fixed before its run. The disk round asked which change to a server's disk use lifts PERF-09 most ([probes/disk](../../probes/disk/README.md)). The numbers are of commit `8f555bb8` against `42460e72` ([perf/laptop/results/2026-12-28](../../perf/laptop/results/2026-12-28/README.md)).

When it was due, and what waited: at once. Until the answer the design's code was out of the tree, as the rule says. Nothing else waited on it.

## The question

A server's recorder keeps a file, the tape, of all that came in. A client's frame often holds writes for two kernel threads, and each put the whole frame on its tape. Now each keeps only the messages it took. The leader's tape is half the size, and it shares the disk with the journal.

What the laptop read, each figure the middle of three runs:

- **PERF-09**: 445,096 writes a second, against 401,046. Every run of the design beat every run of the base. The bar is 500,000, so it still misses.
- **PERF-08**: p99 4.23 ms, against 1.92. The base's worst run read 4.07, so the rule says worse. The p50 is 5 µs above the base's highest. Both are far inside the bar of 9.47 ms.
- **PERF-11** and **P4's plain case**: not worse. P4 with calls, which the rule does not count, read 1.02 ms against a worst of 0.98.

PERF-08 sends one write at a time, and the design changes nothing about such a write. Counted twice, by two readers, its tape and journal are the same there. Its slow runs were slow before the timed part began, and so was the base's one slow run. In each round it ran straight after a design that writes 4.5 GiB to the same disk.

**A (recommended): put it in.** The case for it: an 11 % gain on slice 1's stop line, every run better, and half the recorder's bytes on every busy leader. The one miss is explained by counts, not by hope. The case against: the rule fixed before the run says no, and this would be the third cut kept against it, after V5-82 and V5-85. The counts come from a cloud box, not the laptop.

**B: read PERF-08 once more, then decide by it.** The base and the design alone, nine runs each, the order turned from round to round, by the same rule. It takes about an hour of the laptop. The case for it: the rule decides, and with nine runs a design that changes nothing fails about one time in seventy, not one in five. The case against: another sitting, for a pin the design does not touch.

**C: leave it out.** The case for it: the rule stands as fixed. The case against: PERF-09 stays at about 401,000, and nothing else read in this round lifts it.

## Answer

2026-12-28: A, recorded as V5-98 (docs/DECISIONS.md). The smaller tape goes in, an exception to the rule fixed before the run, taken with PERF-08's miss known.

The card counts it as the third cut kept against the rule. It is the fourth time: V5-91 kept two of delivery's steps so.
