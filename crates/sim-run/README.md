# sim-run

The native runner of the simulator. No Node, no fold: the fast loop for
kernel rules.

    cargo run -q --release -p sim-run -- seeds <start> <count>          # one line per seed: seed, events, trace hash
    cargo run -q --release -p sim-run -- fresh <start> <count>          # the same for the fresh-world scenario
    cargo run -q --release -p sim-run -- time  <start> <count> <reps>   # times the seeds, one line per repeat
    cargo run -q --release -p sim-run -- lead <config> <start> <count> --option <O> [--plant <P>]
    cargo run -q --release -p sim-run -- lead-plants --option <O> [--max N] [--only id,...]
    cargo run -q --release -p sim-run -- lead-scripts --option <O>
    cargo run -q --release -p sim-run -- lead-path --option <O>

`lead` runs the leader-path model ([models/leader-path](../../models/leader-path/README.md)): one
line per seed (seed, events, trace hash), then `ok lead <config> <O>: <count> seeds`. A seed whose
monitor fires stops the run with `FAIL lead <config> <O> seed <s>: <the monitor's message>` and exit
code 1; replay it by its seed. `--option` names one stream option of
[models/call-stream](../../models/call-stream/README.md), such as `ka-c0`; there is no default.
The options built are K-a with C0 (`ka-c0`, the control) and with C1 (`ka-c1`), and K-a-gap with
C0 (`kag-c0`); the others are refused. `lead-path` also takes K-b-gap with C0 (`kbg-c0`), built for
that path alone. `--plant` switches on one planted mistake by the page's id, such as `M1o`. On its error
stream it prints the run's counts, what the paths counted, how many times each monitor compared,
and what the `order` monitor counted: pairs whose order broke after a definite answer, after any
other answer, and pairs checked after a definite answer. Then the calls with a row that took their
last answer and how many of them were told `unknown` (of every session, then of the clients), and
the calls whose `ok` a relay passed back. Each pair is checked again at the end of
the seed, once every copy has applied every entry, since an answer may leave before any copy has
applied what it rests on. All eight configurations of the page are built.

`lead-plants` runs each built planted mistake that applies to the option on its configuration
from seed 1 until a monitor
fires (at most `--max` seeds, 200 by default), then each scripted scenario that names it. A line
`caught <id> <rule> caught by <monitor> at seed <s> of <config>; scenario <name>: caught by
<monitor>` each, then `ok lead plants <O>: N of N planted mistakes seen`. A plant not caught, or
first caught by a monitor outside its row on the page, is a `FAIL plant` line.

`lead-scripts` runs each scripted scenario with no plant, which must pass, then with each built
plant that applies to the option and names it, which must be caught by a monitor in its row. It
ends `ok lead scripts <O>: N of N`.

`lead-path` runs the scripted path `call-behind` with the page's dials and prints `path <O>
write-p copies <c> commits <m> ticks <t>; write-q copies <c> commits <m> ticks <t>; cost <n>`, then
`ok lead path`. models/call-stream's second tie-break reads the cost.

The lines of `seeds` are what probe P2's byte check compares with the WASM
build's: [probes/p2](../../probes/p2/README.md).

It is a crate of its own so that the `sim` library stays free of `std`.
