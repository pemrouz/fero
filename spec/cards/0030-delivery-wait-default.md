# Question 30. How long should a busy follower wait before a delivery, by default?

**Answered 2026-12-28 (see the end); open from 2026-12-28.** Yours under V5-40 and V5-87: a wait before a delivery is something users see. V5-87 built the wait as a setting, off, and asked the laptop to read it at 0, 2 and 5 ms before the default is chosen. The numbers are the laptop's ([perf/laptop/results/2026-12-27](../../perf/laptop/results/2026-12-27/README.md), "The wait before a delivery").

When it is due, and what waits: at any time. Until the answer the wait stays off. Nothing else waits on it.

## What the wait does

A follower's link to a client holds its deliveries while the link's last write is less than the wait old, so one socket write carries several batches. A delivery after a quiet spell goes at once, and an answer to a call or a picture never waits. So only a busy link pays, and it pays at most the wait ([client DESIGN](../../client/DESIGN.md) 2.10, "The wait before a frame").

## What the laptop read

PERF-11, three runs at each wait, each figure the middle of three. A delivery's age is the time from the write to the subscriber; each age reads up to 5 ms over the real one at every wait, the same at each.

| Wait | Deliveries a core-second | Age, middle | Age, 99 in 100 |
|---|---|---|---|
| 0 (off) | 842,098 | 7 ms | 12 ms |
| 2 ms | 975,749, +16 % | 8 ms | 13 ms |
| 5 ms | 1,154,120, +37 % | 10 ms | 16 ms |

The runs were steady: the three at each wait lie within 1.6 % of each other, and the slowest delivery of a run moved little (17 to 23 ms in all). These runs had all three of delivery's steps in, as card 0029 asks to keep. With the third out each figure would likely be lower; that was not read. The bar is 3,000,000.

**A (recommended): 5 ms by default.** The case for it: delivery gets 37 % cheaper, the most of the three, and a busy link's deliveries come about 3 ms later at the middle and 4 ms at 99 in 100. That is under a third of a screen's frame at 60 a second. Kafka's producers made the same trade when their 4.0 release moved its wait (`linger.ms`) from 0 to 5 ms by default. The case against: every busy subscriber sees each change up to 5 ms later, and an app where every millisecond counts would want it off.

**B: 2 ms by default.** The case for it: delivery gets 16 % cheaper for about 1 ms more at the middle and at 99 in 100. The case against: less than half the gain of 5 ms, for a bar that is still far off.

**C: off by default, as now.** The case for it: no delivery ever waits. The case against: the largest single gain the laptop has read for PERF-11 is left unused, and the bar stays further off.

**Also: may an app change it?** Today the wait is a dial that only the tests set. The lean is not yet: a server uses the default, and a config key is added when an app needs another value, since every key is something users read and keep. If you say yes, its name is yours too.

## Answer

2026-12-28: A, recorded as V5-92 (docs/DECISIONS.md). The wait is 5 ms by default, and is not a key of the server's config until an app needs another value.

Later that day the owner asked for a key instead: `deliver.wait.ms`, recorded as V5-93.
