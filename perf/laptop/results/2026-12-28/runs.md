# Each run of the eighth sitting

Every run file's own lines, in the order the runs started: its start and end, its fill, its reading and its status (the lines `grep -E '^(started|timing|ended|status|fill|load:|perf08:|perf09:|perf11:|bar:)|p50|p99'` keeps), byte for byte from the laptop (sha256 `97d3c6a3…`). Each run has a line `== <series>/<file>` before it. No run file holds a server's tape bytes, journal bytes or flush times.

```
== perf09/base-1.txt
started 2026-12-28T14:24:00Z, 12 processors, load 0.19 1.37 0.82
fill: 1000000 rows in 19 s; answered 1000000 again 0 links 1
perf09: answered 3241487 over seconds 3 to 13, 324148 a second, from 64 of 64 sessions
ended 2026-12-28T14:24:36Z, load 2.88 1.89 1.01
status 0
== perf09/kept-c-1.txt
started 2026-12-28T14:27:58Z, 12 processors, load 0.10 0.97 0.81
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4093591 over seconds 3 to 13, 409359 a second, from 64 of 64 sessions
ended 2026-12-28T14:28:31Z, load 3.72 1.74 1.08
status 0
== perf09/kept-refill-1.txt
started 2026-12-28T14:31:33Z, 12 processors, load 0.19 0.96 0.88
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4131669 over seconds 3 to 13, 413166 a second, from 64 of 64 sessions
ended 2026-12-28T14:32:00Z, load 4.11 1.80 1.16
status 0
== perf09/kept-a-1.txt
started 2026-12-28T14:35:07Z, 12 processors, load 0.30 1.00 0.96
fill: 1000000 rows in 26 s; answered 1000000 again 0 links 1
perf09: answered 4450967 over seconds 3 to 13, 445096 a second, from 64 of 64 sessions
ended 2026-12-28T14:35:49Z, load 8.92 2.97 1.62
status 0
== perf09/kept-ac-1.txt
started 2026-12-28T14:39:46Z, 12 processors, load 0.27 1.38 1.26
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 3323334 over seconds 3 to 13, 332333 a second, from 64 of 64 sessions
ended 2026-12-28T14:40:19Z, load 2.66 1.82 1.41
status 0
== perf09/base-2.txt
started 2026-12-28T14:42:56Z, 12 processors, load 0.19 1.07 1.18
fill: 1000000 rows in 28 s; answered 1000000 again 0 links 1
perf09: answered 4010469 over seconds 3 to 13, 401046 a second, from 64 of 64 sessions
ended 2026-12-28T14:43:40Z, load 4.74 2.05 1.50
status 0
== perf09/kept-c-2.txt
started 2026-12-28T14:46:58Z, 12 processors, load 0.18 1.07 1.22
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4202917 over seconds 3 to 13, 420291 a second, from 64 of 64 sessions
ended 2026-12-28T14:47:28Z, load 4.87 2.09 1.55
status 0
== perf09/kept-refill-2.txt
started 2026-12-28T14:50:51Z, 12 processors, load 0.18 1.06 1.24
fill: 1000000 rows in 11 s; answered 1000000 again 0 links 1
perf09: answered 4009347 over seconds 3 to 13, 400934 a second, from 64 of 64 sessions
ended 2026-12-28T14:51:20Z, load 6.07 2.30 1.64
status 0
== perf09/kept-a-2.txt
started 2026-12-28T14:54:57Z, 12 processors, load 0.19 1.14 1.30
fill: 1000000 rows in 20 s; answered 1000000 again 0 links 1
perf09: answered 4536477 over seconds 3 to 13, 453647 a second, from 64 of 64 sessions
ended 2026-12-28T14:55:33Z, load 4.87 2.17 1.64
status 0
== perf09/kept-ac-2.txt
started 2026-12-28T14:58:50Z, 12 processors, load 0.17 1.12 1.32
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4506815 over seconds 3 to 13, 450681 a second, from 64 of 64 sessions
ended 2026-12-28T14:59:25Z, load 4.92 2.10 1.64
status 0
== perf09/base-3.txt
started 2026-12-28T15:02:37Z, 12 processors, load 0.19 1.09 1.32
fill: 1000000 rows in 27 s; answered 1000000 again 0 links 1
perf09: answered 4096853 over seconds 3 to 13, 409685 a second, from 64 of 64 sessions
ended 2026-12-28T15:03:21Z, load 4.28 1.99 1.61
status 0
== perf09/kept-c-3.txt
started 2026-12-28T15:06:33Z, 12 processors, load 0.18 1.05 1.31
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4141479 over seconds 3 to 13, 414147 a second, from 64 of 64 sessions
ended 2026-12-28T15:07:03Z, load 6.29 2.38 1.74
status 0
== perf09/kept-refill-3.txt
started 2026-12-28T15:10:50Z, 12 processors, load 0.19 1.16 1.38
fill: 1000000 rows in 13 s; answered 1000000 again 0 links 1
perf09: answered 3992359 over seconds 3 to 13, 399235 a second, from 64 of 64 sessions
ended 2026-12-28T15:11:21Z, load 5.23 2.24 1.73
status 0
== perf09/kept-a-3.txt
started 2026-12-28T15:14:54Z, 12 processors, load 0.19 1.14 1.39
fill: 1000000 rows in 21 s; answered 1000000 again 0 links 1
perf09: answered 4439969 over seconds 3 to 13, 443996 a second, from 64 of 64 sessions
ended 2026-12-28T15:15:31Z, load 4.61 2.10 1.70
status 0
== perf09/kept-ac-3.txt
started 2026-12-28T15:18:44Z, 12 processors, load 0.32 1.13 1.38
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1
perf09: answered 4438882 over seconds 3 to 13, 443888 a second, from 64 of 64 sessions
ended 2026-12-28T15:19:17Z, load 6.93 2.55 1.84
status 0
== perf08/base-1.txt
started 2026-12-28T15:22:55Z, 12 processors, load 0.19 1.24 1.45
fill: 100000 rows in 6 s, one session at a window of 256
timing from 15:23:07Z for 60 s
load: answered 128690 again 0 links 1
perf08: 27734 writes timed at server 1; p50 1197 us, p99 4074 us, max 15401 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 4.074 ms: within (judged)
ended 2026-12-28T15:24:07Z, load 1.38 1.45 1.52
status 0
== perf08/kept-c-1.txt
started 2026-12-28T15:26:14Z, 12 processors, load 0.18 0.96 1.33
fill: 100000 rows in 1 s, one session at a window of 256
timing from 15:26:25Z for 60 s
load: answered 131943 again 0 links 1
perf08: 29449 writes timed at server 1; p50 1203 us, p99 3057 us, max 8977 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 3.057 ms: within (judged)
ended 2026-12-28T15:27:26Z, load 1.51 1.19 1.38
status 0
== perf08/kept-a-1.txt
started 2026-12-28T15:29:27Z, 12 processors, load 0.18 0.78 1.20
fill: 100000 rows in 7 s, one session at a window of 256
timing from 15:29:40Z for 60 s
load: answered 128144 again 0 links 1
perf08: 27195 writes timed at server 1; p50 1209 us, p99 4389 us, max 9917 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 4.389 ms: within (judged)
ended 2026-12-28T15:30:40Z, load 1.77 1.20 1.32
status 0
== perf08/base-2.txt
started 2026-12-28T15:32:57Z, 12 processors, load 0.25 0.76 1.14
fill: 100000 rows in 2 s, one session at a window of 256
timing from 15:33:05Z for 60 s
load: answered 132118 again 0 links 1
perf08: 29595 writes timed at server 1; p50 1196 us, p99 1898 us, max 16589 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 1.898 ms: within (judged)
ended 2026-12-28T15:34:05Z, load 1.00 0.89 1.15
status 0
== perf08/kept-c-2.txt
started 2026-12-28T15:35:51Z, 12 processors, load 0.26 0.65 1.04
fill: 100000 rows in 1 s, one session at a window of 256
timing from 15:36:02Z for 60 s
load: answered 131829 again 0 links 1
perf08: 29335 writes timed at server 1; p50 1210 us, p99 4214 us, max 14712 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 4.214 ms: within (judged)
ended 2026-12-28T15:37:02Z, load 1.85 1.09 1.16
status 0
== perf08/kept-a-2.txt
started 2026-12-28T15:39:24Z, 12 processors, load 0.23 0.70 1.00
fill: 100000 rows in 6 s, one session at a window of 256
timing from 15:39:36Z for 60 s
load: answered 128430 again 0 links 1
perf08: 27470 writes timed at server 1; p50 1204 us, p99 4228 us, max 10613 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 4.228 ms: within (judged)
ended 2026-12-28T15:40:37Z, load 1.94 1.11 1.12
status 0
== perf08/base-3.txt
started 2026-12-28T15:43:03Z, 12 processors, load 0.19 0.69 0.96
fill: 100000 rows in 2 s, one session at a window of 256
timing from 15:43:11Z for 60 s
load: answered 132072 again 0 links 1
perf08: 29595 writes timed at server 1; p50 1199 us, p99 1916 us, max 8651 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 1.916 ms: within (judged)
ended 2026-12-28T15:44:11Z, load 1.95 1.10 1.08
status 0
== perf08/kept-c-3.txt
started 2026-12-28T15:46:38Z, 12 processors, load 0.23 0.69 0.93
fill: 100000 rows in 1 s, one session at a window of 256
timing from 15:46:49Z for 60 s
load: answered 132262 again 0 links 1
perf08: 29781 writes timed at server 1; p50 1209 us, p99 1636 us, max 16767 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 1.636 ms: within (judged)
ended 2026-12-28T15:47:49Z, load 0.88 0.84 0.96
status 0
== perf08/kept-a-3.txt
started 2026-12-28T15:49:21Z, 12 processors, load 0.19 0.61 0.87
fill: 100000 rows in 1 s, one session at a window of 256
timing from 15:49:28Z for 60 s
load: answered 132044 again 0 links 1
perf08: 29547 writes timed at server 1; p50 1204 us, p99 1985 us, max 15830 us; 0 asks refused, not timed
bar: C 8.971 ms + 0.5 ms = 9.471 ms; p99 1.985 ms: within (judged)
ended 2026-12-28T15:50:29Z, load 1.32 0.88 0.95
status 0
== perf11/base-1.txt
started 2026-12-28T15:52:26Z, 12 processors, load 0.19 0.60 0.83
perf11: delivered 12803328 over seconds 3 to 13, 1280332 a second; server 2's CPU 11.390 s over them; 1124084 a core-second against 3000000
perf11 age: p50 10 p99 16 most 23 of 15362400 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T15:52:45Z, load 1.81 0.92 0.93
status 0
== perf11/kept-c-1.txt
started 2026-12-28T15:55:01Z, 12 processors, load 0.25 0.60 0.80
perf11: delivered 12799473 over seconds 3 to 13, 1279947 a second; server 2's CPU 17.630 s over them; 726005 a core-second against 3000000
perf11 age: p50 6 p99 12 most 18 of 15361611 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T15:55:24Z, load 2.58 1.11 0.97
status 0
== perf11/kept-a-1.txt
started 2026-12-28T15:58:06Z, 12 processors, load 0.18 0.66 0.81
perf11: delivered 12803881 over seconds 3 to 13, 1280388 a second; server 2's CPU 11.250 s over them; 1138122 a core-second against 3000000
perf11 age: p50 10 p99 16 most 21 of 15366121 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T15:58:23Z, load 1.96 1.03 0.94
status 0
== perf11/base-2.txt
started 2026-12-28T16:00:45Z, 12 processors, load 0.19 0.64 0.80
perf11: delivered 12799742 over seconds 3 to 13, 1279974 a second; server 2's CPU 11.300 s over them; 1132720 a core-second against 3000000
perf11 age: p50 10 p99 16 most 22 of 15362550 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:01:03Z, load 1.34 0.88 0.87
status 0
== perf11/kept-c-2.txt
started 2026-12-28T16:03:05Z, 12 processors, load 0.19 0.59 0.77
perf11: delivered 12794323 over seconds 3 to 13, 1279432 a second; server 2's CPU 17.880 s over them; 715566 a core-second against 3000000
perf11 age: p50 6 p99 12 most 19 of 15360478 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:03:27Z, load 2.51 1.09 0.93
status 0
== perf11/kept-a-2.txt
started 2026-12-28T16:05:59Z, 12 processors, load 0.19 0.64 0.78
perf11: delivered 12799622 over seconds 3 to 13, 1279962 a second; server 2's CPU 11.360 s over them; 1126727 a core-second against 3000000
perf11 age: p50 10 p99 16 most 23 of 15355053 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:06:17Z, load 1.63 0.94 0.87
status 0
== perf11/base-3.txt
started 2026-12-28T16:08:24Z, 12 processors, load 0.25 0.62 0.76
perf11: delivered 12798168 over seconds 3 to 13, 1279816 a second; server 2's CPU 11.220 s over them; 1140656 a core-second against 3000000
perf11 age: p50 10 p99 16 most 24 of 15356120 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:08:42Z, load 1.91 0.97 0.87
status 0
== perf11/kept-c-3.txt
started 2026-12-28T16:11:04Z, 12 processors, load 0.17 0.59 0.74
perf11: delivered 12801430 over seconds 3 to 13, 1280143 a second; server 2's CPU 17.520 s over them; 730675 a core-second against 3000000
perf11 age: p50 6 p99 12 most 25 of 15358784 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:11:26Z, load 2.11 0.99 0.87
status 0
== perf11/kept-a-3.txt
started 2026-12-28T16:13:53Z, 12 processors, load 0.23 0.63 0.75
perf11: delivered 12803084 over seconds 3 to 13, 1280308 a second; server 2's CPU 11.260 s over them; 1137041 a core-second against 3000000
perf11 age: p50 10 p99 16 most 21 of 15359615 deliveries (recorded)
perf11: under its bar, a miss (judged)
ended 2026-12-28T16:14:11Z, load 2.18 1.04 0.88
status 0
== p4-real/base-1.txt
started 2026-12-28T16:16:39Z, 12 processors, load 0.17 0.63 0.74
fill: 1000000 rows in 19 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 20480 of 20480 steps; window p50 0.0440 p99 0.1840 max 0.9145 ms
p4-real plain run 1: with the wake counted p50 0.0675 p99 0.2785 max 2.6265 ms
p4-real plain run 1: kernel step (server 1, its life) 1370245 steps, p50 0.0020 p99 0.1510 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0440 p99 0.1840 max 0.9145 ms, 20480 windows
p4-real plain: with the wake counted, pooled: p50 0.0675 p99 0.2785 max 2.6265 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1510 max 10.0005 ms, 1370245 steps
p4-real plain: p99 with the wake 0.2785 ms, within 0.3 ms (judged)
fill: 1000000 rows in 64 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 33660 of 33660 steps; window p50 0.1805 p99 0.8625 max 5.7360 ms
p4-real calls run 1: with the wake counted p50 0.1965 p99 0.9725 max 5.7370 ms
p4-real calls run 1: kernel step (server 1, its life) 1025290 steps, p50 0.0025 p99 0.2765 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1805 p99 0.8625 max 5.7360 ms, 33660 windows
p4-real calls: with the wake counted, pooled: p50 0.1965 p99 0.9725 max 5.7370 ms
p4-real calls: the kernel step, pooled: p50 0.0025 p99 0.2765 max 10.0005 ms, 1025290 steps
p4-real calls: p99 with the wake 0.9725 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 64 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 13817 of 13817 steps; window p50 0.3985 p99 1.1635 max 3.6750 ms
p4-real sum run 1: with the wake counted p50 0.4285 p99 1.3135 max 10.0005 ms
p4-real sum run 1: kernel step (server 1, its life) 761293 steps, p50 0.0025 p99 0.2580 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.3985 p99 1.1635 max 3.6750 ms, 13817 windows
p4-real sum: with the wake counted, pooled: p50 0.4285 p99 1.3135 max 10.0005 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2580 max 10.0005 ms, 761293 steps
p4-real sum: p99 with the wake 1.3135 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T16:22:17Z, load 5.03 3.62 2.10
status 0
== p4-real/kept-c-1.txt
started 2026-12-28T16:25:35Z, 12 processors, load 0.22 1.86 1.69
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 41227 of 41227 steps; window p50 0.0305 p99 0.1060 max 0.7820 ms
p4-real plain run 1: with the wake counted p50 0.0455 p99 0.1590 max 5.8850 ms
p4-real plain run 1: kernel step (server 1, its life) 1945520 steps, p50 0.0020 p99 0.1190 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0305 p99 0.1060 max 0.7820 ms, 41227 windows
p4-real plain: with the wake counted, pooled: p50 0.0455 p99 0.1590 max 5.8850 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1190 max 10.0005 ms, 1945520 steps
p4-real plain: p99 with the wake 0.1590 ms, within 0.3 ms (judged)
fill: 1000000 rows in 33 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 63964 of 63964 steps; window p50 0.1250 p99 0.5745 max 9.1940 ms
p4-real calls run 1: with the wake counted p50 0.1405 p99 0.6250 max 9.3210 ms
p4-real calls run 1: kernel step (server 1, its life) 1646562 steps, p50 0.0020 p99 0.1965 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1250 p99 0.5745 max 9.1940 ms, 63964 windows
p4-real calls: with the wake counted, pooled: p50 0.1405 p99 0.6250 max 9.3210 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.1965 max 10.0005 ms, 1646562 steps
p4-real calls: p99 with the wake 0.6250 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 34 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 15402 of 15402 steps; window p50 0.3905 p99 0.9415 max 7.7770 ms
p4-real sum run 1: with the wake counted p50 0.4175 p99 1.0410 max 10.0005 ms
p4-real sum run 1: kernel step (server 1, its life) 1083357 steps, p50 0.0025 p99 0.1960 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.3905 p99 0.9415 max 7.7770 ms, 15402 windows
p4-real sum: with the wake counted, pooled: p50 0.4175 p99 1.0410 max 10.0005 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.1960 max 10.0005 ms, 1083357 steps
p4-real sum: p99 with the wake 1.0410 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T16:31:05Z, load 4.43 3.50 2.49
status 0
== p4-real/kept-a-1.txt
started 2026-12-28T16:34:17Z, 12 processors, load 0.26 1.86 2.03
fill: 1000000 rows in 24 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 21210 of 21210 steps; window p50 0.0415 p99 0.1515 max 1.4130 ms
p4-real plain run 1: with the wake counted p50 0.0645 p99 0.2450 max 5.3300 ms
p4-real plain run 1: kernel step (server 1, its life) 1387730 steps, p50 0.0020 p99 0.1565 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0415 p99 0.1515 max 1.4130 ms, 21210 windows
p4-real plain: with the wake counted, pooled: p50 0.0645 p99 0.2450 max 5.3300 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1565 max 10.0005 ms, 1387730 steps
p4-real plain: p99 with the wake 0.2450 ms, within 0.3 ms (judged)
fill: 1000000 rows in 30 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 32966 of 32966 steps; window p50 0.1750 p99 0.9090 max 4.3015 ms
p4-real calls run 1: with the wake counted p50 0.1900 p99 1.0245 max 4.7955 ms
p4-real calls run 1: kernel step (server 1, its life) 1022069 steps, p50 0.0020 p99 0.2590 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1750 p99 0.9090 max 4.3015 ms, 32966 windows
p4-real calls: with the wake counted, pooled: p50 0.1900 p99 1.0245 max 4.7955 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.2590 max 10.0005 ms, 1022069 steps
p4-real calls: p99 with the wake 1.0245 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 66 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 10056 of 10056 steps; window p50 0.5450 p99 1.2960 max 3.3860 ms
p4-real sum run 1: with the wake counted p50 0.5805 p99 1.3940 max 8.4690 ms
p4-real sum run 1: kernel step (server 1, its life) 772182 steps, p50 0.0025 p99 0.2595 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.5450 p99 1.2960 max 3.3860 ms, 10056 windows
p4-real sum: with the wake counted, pooled: p50 0.5805 p99 1.3940 max 8.4690 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2595 max 10.0005 ms, 772182 steps
p4-real sum: p99 with the wake 1.3940 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T16:39:27Z, load 4.68 4.00 2.96
status 0
== p4-real/base-2.txt
started 2026-12-28T16:42:49Z, 12 processors, load 0.18 2.06 2.39
fill: 1000000 rows in 21 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 21945 of 21945 steps; window p50 0.0425 p99 0.1530 max 0.8345 ms
p4-real plain run 1: with the wake counted p50 0.0645 p99 0.2445 max 2.6050 ms
p4-real plain run 1: kernel step (server 1, its life) 1383882 steps, p50 0.0020 p99 0.1485 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0425 p99 0.1530 max 0.8345 ms, 21945 windows
p4-real plain: with the wake counted, pooled: p50 0.0645 p99 0.2445 max 2.6050 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1485 max 10.0005 ms, 1383882 steps
p4-real plain: p99 with the wake 0.2445 ms, within 0.3 ms (judged)
fill: 1000000 rows in 64 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 34140 of 34140 steps; window p50 0.1770 p99 0.8680 max 4.1035 ms
p4-real calls run 1: with the wake counted p50 0.1930 p99 0.9775 max 4.1265 ms
p4-real calls run 1: kernel step (server 1, its life) 1030794 steps, p50 0.0020 p99 0.2755 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1770 p99 0.8680 max 4.1035 ms, 34140 windows
p4-real calls: with the wake counted, pooled: p50 0.1930 p99 0.9775 max 4.1265 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.2755 max 10.0005 ms, 1030794 steps
p4-real calls: p99 with the wake 0.9775 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 61 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 14111 of 14111 steps; window p50 0.4175 p99 1.0695 max 6.3915 ms
p4-real sum run 1: with the wake counted p50 0.4455 p99 1.1705 max 10.0005 ms
p4-real sum run 1: kernel step (server 1, its life) 761554 steps, p50 0.0025 p99 0.2490 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.4175 p99 1.0695 max 6.3915 ms, 14111 windows
p4-real sum: with the wake counted, pooled: p50 0.4455 p99 1.1705 max 10.0005 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2490 max 10.0005 ms, 761554 steps
p4-real sum: p99 with the wake 1.1705 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T16:48:27Z, load 5.46 4.19 3.25
status 0
== p4-real/kept-c-2.txt
started 2026-12-28T16:52:04Z, 12 processors, load 0.18 2.06 2.59
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 49890 of 49890 steps; window p50 0.0310 p99 0.1115 max 2.0755 ms
p4-real plain run 1: with the wake counted p50 0.0460 p99 0.1655 max 4.9510 ms
p4-real plain run 1: kernel step (server 1, its life) 2212024 steps, p50 0.0020 p99 0.1180 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0310 p99 0.1115 max 2.0755 ms, 49890 windows
p4-real plain: with the wake counted, pooled: p50 0.0460 p99 0.1655 max 4.9510 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1180 max 10.0005 ms, 2212024 steps
p4-real plain: p99 with the wake 0.1655 ms, within 0.3 ms (judged)
fill: 1000000 rows in 33 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 62995 of 62995 steps; window p50 0.1305 p99 0.5625 max 5.8680 ms
p4-real calls run 1: with the wake counted p50 0.1470 p99 0.6130 max 5.9305 ms
p4-real calls run 1: kernel step (server 1, its life) 1626612 steps, p50 0.0020 p99 0.2070 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1305 p99 0.5625 max 5.8680 ms, 62995 windows
p4-real calls: with the wake counted, pooled: p50 0.1470 p99 0.6130 max 5.9305 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.2070 max 10.0005 ms, 1626612 steps
p4-real calls: p99 with the wake 0.6130 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 34 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 15414 of 15414 steps; window p50 0.4030 p99 0.9675 max 4.2235 ms
p4-real sum run 1: with the wake counted p50 0.4300 p99 1.0715 max 5.7765 ms
p4-real sum run 1: kernel step (server 1, its life) 1087722 steps, p50 0.0025 p99 0.1965 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.4030 p99 0.9675 max 4.2235 ms, 15414 windows
p4-real sum: with the wake counted, pooled: p50 0.4300 p99 1.0715 max 5.7765 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.1965 max 10.0005 ms, 1087722 steps
p4-real sum: p99 with the wake 1.0715 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T16:57:42Z, load 4.25 3.76 3.22
status 0
== p4-real/kept-a-2.txt
started 2026-12-28T17:01:24Z, 12 processors, load 0.19 1.85 2.55
fill: 1000000 rows in 28 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 22118 of 22118 steps; window p50 0.0415 p99 0.1585 max 0.8095 ms
p4-real plain run 1: with the wake counted p50 0.0645 p99 0.2520 max 3.4700 ms
p4-real plain run 1: kernel step (server 1, its life) 1436190 steps, p50 0.0020 p99 0.1500 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0415 p99 0.1585 max 0.8095 ms, 22118 windows
p4-real plain: with the wake counted, pooled: p50 0.0645 p99 0.2520 max 3.4700 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1500 max 10.0005 ms, 1436190 steps
p4-real plain: p99 with the wake 0.2520 ms, within 0.3 ms (judged)
fill: 1000000 rows in 29 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 32998 of 32998 steps; window p50 0.2005 p99 1.0260 max 5.2355 ms
p4-real calls run 1: with the wake counted p50 0.2180 p99 1.1285 max 5.2885 ms
p4-real calls run 1: kernel step (server 1, its life) 1010928 steps, p50 0.0020 p99 0.3010 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.2005 p99 1.0260 max 5.2355 ms, 32998 windows
p4-real calls: with the wake counted, pooled: p50 0.2180 p99 1.1285 max 5.2885 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.3010 max 10.0005 ms, 1010928 steps
p4-real calls: p99 with the wake 1.1285 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 64 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 12562 of 12562 steps; window p50 0.4230 p99 1.1505 max 4.0250 ms
p4-real sum run 1: with the wake counted p50 0.4515 p99 1.2400 max 6.9905 ms
p4-real sum run 1: kernel step (server 1, its life) 763045 steps, p50 0.0025 p99 0.2485 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.4230 p99 1.1505 max 4.0250 ms, 12562 windows
p4-real sum: with the wake counted, pooled: p50 0.4515 p99 1.2400 max 6.9905 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2485 max 10.0005 ms, 763045 steps
p4-real sum: p99 with the wake 1.2400 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T17:06:37Z, load 5.31 4.16 3.40
status 0
== p4-real/base-3.txt
started 2026-12-28T17:10:24Z, 12 processors, load 0.23 2.00 2.68
fill: 1000000 rows in 25 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 21908 of 21908 steps; window p50 0.0425 p99 0.1600 max 0.8725 ms
p4-real plain run 1: with the wake counted p50 0.0640 p99 0.2485 max 4.9950 ms
p4-real plain run 1: kernel step (server 1, its life) 1426499 steps, p50 0.0020 p99 0.1475 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0425 p99 0.1600 max 0.8725 ms, 21908 windows
p4-real plain: with the wake counted, pooled: p50 0.0640 p99 0.2485 max 4.9950 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1475 max 10.0005 ms, 1426499 steps
p4-real plain: p99 with the wake 0.2485 ms, within 0.3 ms (judged)
fill: 1000000 rows in 65 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 38330 of 38330 steps; window p50 0.1610 p99 0.8210 max 5.4085 ms
p4-real calls run 1: with the wake counted p50 0.1765 p99 0.9050 max 5.4450 ms
p4-real calls run 1: kernel step (server 1, its life) 1009457 steps, p50 0.0020 p99 0.2625 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1610 p99 0.8210 max 5.4085 ms, 38330 windows
p4-real calls: with the wake counted, pooled: p50 0.1765 p99 0.9050 max 5.4450 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.2625 max 10.0005 ms, 1009457 steps
p4-real calls: p99 with the wake 0.9050 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 65 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 9678 of 9678 steps; window p50 0.5790 p99 1.4235 max 5.6065 ms
p4-real sum run 1: with the wake counted p50 0.6165 p99 1.5665 max 9.7135 ms
p4-real sum run 1: kernel step (server 1, its life) 779353 steps, p50 0.0025 p99 0.2670 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.5790 p99 1.4235 max 5.6065 ms, 9678 windows
p4-real sum: with the wake counted, pooled: p50 0.6165 p99 1.5665 max 9.7135 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2670 max 10.0005 ms, 779353 steps
p4-real sum: p99 with the wake 1.5665 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T17:16:10Z, load 5.09 4.04 3.40
status 0
== p4-real/kept-c-3.txt
started 2026-12-28T17:19:37Z, 12 processors, load 0.17 2.00 2.71
fill: 1000000 rows in 9 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 40023 of 40023 steps; window p50 0.0310 p99 0.1125 max 1.4080 ms
p4-real plain run 1: with the wake counted p50 0.0465 p99 0.1670 max 2.5180 ms
p4-real plain run 1: kernel step (server 1, its life) 1906605 steps, p50 0.0020 p99 0.1225 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0310 p99 0.1125 max 1.4080 ms, 40023 windows
p4-real plain: with the wake counted, pooled: p50 0.0465 p99 0.1670 max 2.5180 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1225 max 10.0005 ms, 1906605 steps
p4-real plain: p99 with the wake 0.1670 ms, within 0.3 ms (judged)
fill: 1000000 rows in 33 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 62189 of 62189 steps; window p50 0.1190 p99 0.5860 max 6.6730 ms
p4-real calls run 1: with the wake counted p50 0.1340 p99 0.6380 max 6.7010 ms
p4-real calls run 1: kernel step (server 1, its life) 1608101 steps, p50 0.0020 p99 0.1895 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1190 p99 0.5860 max 6.6730 ms, 62189 windows
p4-real calls: with the wake counted, pooled: p50 0.1340 p99 0.6380 max 6.7010 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.1895 max 10.0005 ms, 1608101 steps
p4-real calls: p99 with the wake 0.6380 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 34 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 15316 of 15316 steps; window p50 0.4030 p99 0.9645 max 3.5200 ms
p4-real sum run 1: with the wake counted p50 0.4300 p99 1.0590 max 8.6080 ms
p4-real sum run 1: kernel step (server 1, its life) 1085883 steps, p50 0.0025 p99 0.1965 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.4030 p99 0.9645 max 3.5200 ms, 15316 windows
p4-real sum: with the wake counted, pooled: p50 0.4300 p99 1.0590 max 8.6080 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.1965 max 10.0005 ms, 1085883 steps
p4-real sum: p99 with the wake 1.0590 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T17:25:09Z, load 3.89 3.45 3.18
status 0
== p4-real/kept-a-3.txt
started 2026-12-28T17:28:11Z, 12 processors, load 0.19 1.88 2.61
fill: 1000000 rows in 28 s; answered 1000000 again 0 links 1; stop: yes
p4-real plain run 1: windows 23022 of 23022 steps; window p50 0.0425 p99 0.1590 max 1.0335 ms
p4-real plain run 1: with the wake counted p50 0.0640 p99 0.2535 max 6.0395 ms
p4-real plain run 1: kernel step (server 1, its life) 1425728 steps, p50 0.0020 p99 0.1500 max 10.0005 ms
p4-real plain: the window, pooled over its runs: p50 0.0425 p99 0.1590 max 1.0335 ms, 23022 windows
p4-real plain: with the wake counted, pooled: p50 0.0640 p99 0.2535 max 6.0395 ms
p4-real plain: the kernel step, pooled: p50 0.0020 p99 0.1500 max 10.0005 ms, 1425728 steps
p4-real plain: p99 with the wake 0.2535 ms, within 0.3 ms (judged)
fill: 1000000 rows in 53 s; answered 1000000 again 0 links 1; stop: yes
p4-real calls run 1: windows 36877 of 36877 steps; window p50 0.1570 p99 0.8315 max 4.4660 ms
p4-real calls run 1: with the wake counted p50 0.1715 p99 0.9185 max 7.9510 ms
p4-real calls run 1: kernel step (server 1, its life) 1004095 steps, p50 0.0020 p99 0.2645 max 10.0005 ms
p4-real calls: the window, pooled over its runs: p50 0.1570 p99 0.8315 max 4.4660 ms, 36877 windows
p4-real calls: with the wake counted, pooled: p50 0.1715 p99 0.9185 max 7.9510 ms
p4-real calls: the kernel step, pooled: p50 0.0020 p99 0.2645 max 10.0005 ms, 1004095 steps
p4-real calls: p99 with the wake 0.9185 ms, over 0.3 ms, a miss (judged)
fill: 1000000 rows in 64 s; answered 1000000 again 0 links 1; stop: yes
p4-real sum run 1: windows 10010 of 10010 steps; window p50 0.5410 p99 1.3095 max 3.2265 ms
p4-real sum run 1: with the wake counted p50 0.5780 p99 1.4885 max 7.6725 ms
p4-real sum run 1: kernel step (server 1, its life) 776614 steps, p50 0.0025 p99 0.2530 max 10.0005 ms
p4-real sum: the window, pooled over its runs: p50 0.5410 p99 1.3095 max 3.2265 ms, 10010 windows
p4-real sum: with the wake counted, pooled: p50 0.5780 p99 1.4885 max 7.6725 ms
p4-real sum: the kernel step, pooled: p50 0.0025 p99 0.2530 max 10.0005 ms, 776614 steps
p4-real sum: p99 with the wake 1.4885 ms, over 0.3 ms, a miss (judged)
ended 2026-12-28T17:33:48Z, load 5.82 4.56 3.58
status 0
```
