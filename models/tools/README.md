# models/tools

`mutants.py` scores a TLA+ model's one-rule mutants. It counts them the
way decision V5-62 asks for slice 2's models, by REQUIREMENTS DEV-10 (c)
and (d). DEV-03's bar is 85 %. It needs Python 3 and nothing else
installed, plus Java and TLC's jar (`TLA_JAR`).

A **mutant** is the model with one small change. A good model catches it:
TLC finds a broken property. The score is the share of mutants caught.

## What it does

1. **It finds the sites.** It reads the marks (below) in the model's text.
   A site is one guard (a condition an action needs) or one update (a new
   value an action gives a variable).
2. **It finds the rules, by ablation.** It drops each site alone and runs
   TLC on each bound. A dropped guard becomes `TRUE`. A dropped update
   keeps the old value. A site is a **rule** only if a property then
   fails. A site whose drop breaks nothing is not a rule, and gets no
   mutants.
3. **It makes the mutants of the rules**, from the text, with no hand
   list:
   - **drop**: the rule's own drop (from step 2);
   - **flip**: each comparison inside the rule, `<` and `<=`, `>` and `>=`;
   - **swap**: two entries of one update whose order has a meaning.
4. **It runs each mutant** and puts it in one class (below).
5. **It scores**: caught / (made - equivalent - frame-dead), against 85 %.

The drops of rules are caught by their own definition: a site is a rule
only because its drop breaks a property. So the output gives the flips
and swaps apart, on the last line too, and the drops and the whole in
`mutants.md`. The bar is read on the whole.

## The marks

The model's author puts these in the model. The tool reads nothing else.

- `\* MUTATE-BEGIN` and `\* MUTATE-END`, each on a line of its own. Only
  the lines between them are read. There may be several such regions.
  Keep `Init`, the properties and the world's own steps outside them.
- A `/\` bullet with no primed variable is one **guard**. Put one
  condition on each bullet line: `a /\ b` on one line is one site. A
  bullet whose item is itself a list of bullets (`/\ /\ a`, with `/\ b`
  under it) is not a site; its inner bullets are.
- A `/\ v' = e` bullet (or `/\ v' \in e`) is one **update** of `v`. Its
  drop is `v' = v`.
- `Upd(old, new)` marks a finer update inside a value, such as one field
  of an EXCEPT: `pc' = [pc EXCEPT ![p] = Upd(@, "cs")]`. The model defines
  `Upd(old, new) == new` outside the regions. The drop keeps `old`. A
  bullet that holds `Upd` marks is not a site itself.
- `\* env` at the end of a line: the sites that start on that line, and
  the comparisons on it, belong to the world (its bounds, its own steps).
  They are never mutated and never counted.
- `\* later: <slice>` at the end of a line: the sites that start on that
  line, and the comparisons on it, are **frame-dead**. This slice's frame
  never reaches them. Their mutants are listed but not run, and they
  count at `<slice>`. The tag is not taken on trust: each such site is
  dropped and run like the others, and the tag is accepted only if that
  drop is equivalent on every bound. Otherwise the frame does reach the
  site, and the last line starts `FAIL` and names the line.
- A tag goes on the line where its site starts. A tag on a line that
  goes on with a site begun on an earlier line (the second line of a
  long guard) stops the tool with an error, since it would cover nothing.
  A tag on a line with no site at all is listed as a note.

These are not sites: `v' = v` (it changes nothing), `UNCHANGED`, and a
call of an action such as `/\ Go(1)` (the sites inside `Go` are its own).

The tool lists, as a **note**, each thing in a region that no site
covers, so that nothing is left out unseen. The author reads the notes
and decides: rewrite the text as bullets, or leave it.

- a comparison outside any site: it is not flipped;
- a primed variable outside any site: no update of it is made there.
  This is so for `/\ x' = 1 /\ UNCHANGED y` on one line, an action with
  no bullets, the arms of an `IF` or a `CASE`, and a `LET`'s
  definitions. `v' = v` gets no note: it changes nothing;
- an `IF` whose condition holds no site, a `CASE`, and a `LET` whose
  definitions hold no site;
- a call of an action defined outside the regions, such as `/\ Send(1)`:
  nothing in it is mutated.

An example, from the self test's toy:

```tla
\* MUTATE-BEGIN
Acquire(p) ==
  /\ pc[p] = "idle"                      \* a guard
  /\ held < 1                            \* a guard, with one flip
  /\ done < Max                          \* env
  /\ held' = held + 1                    \* an update
  /\ pc' = [pc EXCEPT ![p] = "cs"]       \* an update
  /\ UNCHANGED <<done, log, bin, n>>     \* not a site
...
Take ==
  /\ n > 1
  /\ done >= 1                           \* later: slice 3
  ...
\* MUTATE-END
```

(The comments `\* a guard`, `\* an update` and so on are for this page
only. At a line's end, the tool reads only `\* env` and `\* later:`.)

## Swaps

A swap needs an order. In TLA+, the `v' = ...` bullets of one action
happen at once, so their order means nothing, and the tool does not swap
them. It swaps only:

- two entries a step appends to a sequence: `s \o <<a, b>>`;
- two parts of one EXCEPT: `[f EXCEPT ![i] = a, ![j] = b]`, where the
  later part wins when `i = j`.

Two entries with the same text are not swapped: the swap would change
nothing. A swap belongs to the update's whole list, not to one entry.
When the parts are `Upd` marks (`![1] = Upd(@, a), ![2] = Upd(@, b)`),
each mark is its own site, and the swap is made when any of them is a
rule. It is frame-dead when all of them are `later`.

## How one mutant runs

- It runs on each bound, in the order the `--cfg` flags give.
- The first bound where a property breaks **catches** it. The later
  bounds are not run. The bound and the property are kept.
- Every line TLC prints for a broken property counts: an invariant, an
  action property, a temporal property (one, or several at once), a
  property broken by a first state, an `Assert` that fails, an `ASSUME`
  or a `POSTCONDITION` that is false, and a deadlock when the cfg checks
  for one. TLC names a property by its name, or by its place in the file
  (`line 62, col 9 to line 62, col 18 of module M`), as it does for each
  part of a PROPERTY that is a conjunction. The tool keeps a place in the
  model as the definition that holds it: `Both (line 62, col 9 to line
  62, col 18)`.
- TLC's exit code is read too. If it says a property broke but no line
  says so in a form the tool reads, the tool stops with an error: it must
  learn the form, and a guess could make a rule "not a rule".
- Each run has a **state cap**: `--cap` times the model's own distinct
  states on that bound (10 by default). A run that passes it with nothing
  broken is **unbounded**. A temporal property broken in a run that hit
  the cap is not trusted, since the cap cut the graph: that run is
  unbounded too.
- Each run has a time limit, `--limit` seconds.
- TLC runs with `--workers` workers, 1 by default. With one worker the
  search order is fixed, so the cap cuts in the same place each time.

## The classes

| class | what it means | in the score |
|---|---|---|
| caught | a property broke on some bound | caught |
| ill-formed | TLC could not evaluate it: an error that is no property, such as an index out of range, with TLC's exit code for that (75 to 77, or 255) | counted, not caught |
| unbounded | it passed the state cap with nothing broken | counted, not caught |
| timeout | a run passed the time limit | counted, not caught |
| tlc-failed | Java or TLC stopped for its own reason: the JVM did not start, memory or stack ran out, a signal stopped it, or another exit code | counted, not caught |
| survived | it held on every bound, and its graph is not the model's | counted, not caught |
| equivalent | it held on every bound, and its graph is the model's on each | left out |
| frame-dead | its line is tagged `later` (and the site's drop is equivalent); not run | left out, counted at its slice |

When no bound catches a mutant, its class is the first of ill-formed,
unbounded, timeout, tlc-failed that some bound gave. A mutant that does
not parse stops the tool with an error: the marks were read wrong, and
that is the tool's fault, not the model's.

The score is strict. Ill-formed and unbounded mutants stay in the
denominator and are not caught. `mutants.md` also shows, as a separate
line that is not the score, what the count would be with them counted as
caught.

## The equivalence check

A mutant is equivalent only when a mechanical check says so. The tool
never judges it by hand, and never by counts alone.

- Only a mutant that held on every bound is checked.
- On each bound, if its distinct state count differs from the model's,
  it survived. No graph is needed.
- If the counts are equal, TLC writes both state graphs (`-dump dot`).
  The tool reads each as three sets: the first states, the states, and
  the steps (pairs of states). A state is its printed value. A step from
  a state to itself is stuttering, which every TLA+ spec allows, so it is
  left out. Action names are not compared.
- It is equivalent only if all three sets are equal on every bound. The
  check, with its numbers, is written next to the mutant in
  `mutants.json` and `mutants.md`.

## Commands

TLC's jar must be named by `TLA_JAR`. Java must be on the path.

```sh
export TLA_JAR=/path/to/tla2tools.jar

# the sites the marks give, with no TLC run
python3 models/tools/mutants.py sites Model.tla

# the ablation only: which sites are rules
python3 models/tools/mutants.py ablate Model.tla --cfg small.cfg --cfg big.cfg

# the whole run: ablation, mutants, checks and the score
python3 models/tools/mutants.py run Model.tla --cfg small.cfg --cfg big.cfg --out results/mutants

# the self test
python3 models/tools/mutants.py --selftest
```

Options:

- `--cfg FILE`, once for each bound, in the order to run them.
- `--out DIR`: where `mutants.json` and `mutants.md` go. By default
  `models/tools/target/<name>/out`.
- `--work DIR`: TLC's scratch files. By default
  `models/tools/target/<name>/work`. `target/` is never committed.
- `--limit S`: seconds one TLC run may take (default 3600).
- `--workers N`: TLC workers (default 1).
- `--cap F`: the state cap factor (default 10).
- `--resume`: keep the results already in `--out`'s `mutants.json`.
  `mutants.json` keeps a hash or value of each input: every `.tla` file in
  the model's folder (all are copied in for TLC), each cfg and their
  order, `--limit`, `--cap`, `--workers`, `JAVA_MEM`, the TLC jar's bytes
  and `mutants.py`'s own text. If any of them changed, `--resume` is
  refused, and the tool names each change. Run again without it.
- `--name NAME`: the name on the last line (default the module's name).

Environment: `JAVA_MEM` sets the JVM's memory flags (default `-Xmx2g`).
`HEAVY` names a command to run TLC under.

`run` ends with one line:

```
ok mutants <name>: rules R, made M, equivalent E, frame-dead F, caught C of N (P %), bar 85 %; flips and swaps c of n (p %)
```

C of N is the score, and the bar is read on it. c of n is the share of
the flips and swaps alone, given since the drops are caught by
construction. The line starts `FAIL` when P is under 85, or when a
problem is named after it: an ablation left unfinished (choice 2) or a
`later` tag refused (choice 6). `ablate` ends with `ok ablate <name>:
...`, which counts the rules and the other sites by class, or `FAIL
ablate` with the same problems. The exit code is 0 for `ok`, 1 for
`FAIL`.

`mutants.json` holds every site and every mutant: its class, the bound
and property that caught it, each run's TLC line and time, and the
equivalence check. `mutants.md` is the same as tables, with the tallies
by kind and by class.

## Write the reading first

V5-62 asks for this. Each model's page writes its **reading** before its
mutants run:

- the model file and the bounds (the cfgs), in the order they run;
- the cap and the time limit;
- the workers;
- the rules the ablation found, and the sites that are not rules, with
  their class;
- the `env` and `later` lines, and why each is there; each later site's
  drop must be equivalent, and the reading gives that check;
- the notes the tool gives, and for each, why the text stays as it is or
  how it was rewritten as bullets.

Then the mutants run, and the page adds the score under its reading. Do
not change the marks, the bounds, the cap or the limit after the mutants
have run, to raise the score. If they must change, write a new reading
and run again.

## The self test

`--selftest` checks the tool against answers written by hand, before the
tool ever ran on them. It ends with `ok mutants selftest` only when every
answer matches. Otherwise it prints each difference and ends
`FAIL mutants selftest: ...`.

It has these parts, in the order it runs them.

**TLC's lines** (`selftest/tlc.json`). Each case is the output TLC gives
in one situation, as this TLC prints it, with its exit code and the
verdict the tool must read from it: each form of a broken property (by
name and by place, at the first state, temporal ones alone or several,
at the cap or not), a deadlock, an `Assert`, an `ASSUME` and a
`POSTCONDITION`; the JVM not starting, memory and stack running out, a
signal; errors TLC gives for a spec it cannot evaluate; a spec that does
not parse; and an exit code that says a property broke with no line the
tool reads, where the tool must stop.

**The toy** (`selftest/Toy.tla`, run on `small.cfg` then `big.cfg`).
`selftest/expected.json` gives, for each site and each mutant, the class
the tool must find, and why. The toy has each case the tool must get
right:

- guard rules whose drop is caught (`held < 1`, line 35);
- update rules whose drop is caught (`held' = held + 1`, line 37), and
  one caught only on the second bound (`bin' = ...`, line 52);
- guards that are not needed, whose drop the graph check finds
  equivalent (lines 34 and 50);
- a flip that is equivalent (line 43) and a flip that survives (line 62);
- a guard whose drop is ill-formed (line 49: `log[-1]` of an empty log);
- a guard whose drop is unbounded (line 57);
- updates whose drop survives (lines 58 and 64; line 64's mutant has the
  model's state count, so only the graph check tells it apart);
- a swap that is caught (line 44);
- a flip that is ill-formed (line 52, on the second bound);
- an `env` line (36) and a `later:` line (63). Line 63's drop survives,
  so the frame does reach it: its tag is refused and the toy's run ends
  `FAIL`, with its counts unchanged.

The expected score is: rules 11, made 18, equivalent 1, frame-dead 2,
caught 13 of 15 (86.7 %). The self test also checks the score's sums on
a fixed list where every class appears, and that 17 of 20 is 85.0 % and
passes.

**The reading** (`selftest/Marks.tla`, read only, never model-checked).
It holds the forms the toy lacks: a guard on an action's first line,
`LET` actions, a guard over three lines, strings and comments that hold
`/\` or `<`, `=<` and `\leq`, an EXCEPT with two parts, a sequence with
three entries, tags on lines with no site. It also holds the forms that
give notes: two updates on one bullet line, an action with no bullets,
a call of an action defined outside the regions, an `IF` and a `CASE`
that hold updates, and a nested bullet list, with an EXCEPT of two `Upd`
marks under it. `selftest/marks.json` lists the sites, notes (by line and
kind) and mutants the tool must read from it. Each of those mutants must
also parse in TLC. It also lists two tags put on the second line of a
guard (`\* env`, `\* later: slice 9`): the tool must refuse each.

**The properties** (`selftest/props/Props.tla`, run on `small.cfg` then
`big.cfg`, from a copy). Its cfgs check a `PROPERTY` that is a
conjunction of a state part and a step part (TLC names each part by its
place), a named action property, a liveness property and deadlock.
`selftest/props/expected.json` holds a rule caught by each of these; a
liveness failure in a run that reached the cap, which is not trusted
(line 50); a drop whose graph is the model's on the small bound and not
on the big one (line 45); an EXCEPT with two `Upd` marks, where only the
second is a rule and the swap is still made (line 40); and a `later` tag
whose drop is equivalent, so the tag is accepted (line 51). Then the run
is made again with `--resume`: with nothing changed it runs no TLC and
ends with the same line; after each change of an input (a cfg, the
model, a new `.tla` file, `--limit`, `--cap`, `--workers`, `JAVA_MEM`,
the jar, the tool) it must be refused, and the refusal must name the
change. Expected: rules 14, made 18, equivalent 1, frame-dead 1, caught
15 of 16 (93.8 %); flips and swaps 1 of 2.

**The squeeze** (`selftest/squeeze/Squeeze.tla`, one bound). Its
ablation runs under `selftest/squeeze.py`, given as `HEAVY`, which stops
the JVM from starting for one site, runs TLC out of memory for another,
and waits past the time limit for a third. Each such site is
unfinished, so the `ablate` line must start `FAIL` and name all three.

### Seen red

Each planted mistake was put into a copy of `mutants.py`, and the self
test was run on that copy. It went red each time:

| planted mistake | what the self test said |
|---|---|
| equal state counts taken as equivalent, with no graph check | red, 4 differences: line 64's drop and line 62's flip are `equivalent, want survived`; equivalent 2, want 1; of 14, want 15 |
| an ill-formed run taken as caught, where a run is judged | red, 7 differences: line 49 `rule, want ill-formed`; line 52's flip `caught, want ill-formed`; an extra mutant at line 49; rules 12, made 19, caught 15, of 16 |
| ill-formed counted as caught, where the score is summed | red, 3 differences: caught 14, want 13; the fixed list's sums; 17 of 20 gave 100 % |
| unbounded counted as caught, where the score is summed | red, 1 difference: the fixed list's sums |

In every row the planted tool's own score line for the toy still began
with `ok`, and in the first three it gave a higher score. Only the self
test showed the mistake. (These four were seen before the review that
added TLC's lines, the properties and the squeeze. The toy's line then
began `ok`; its line 63 tag is now refused.)

A review then found mistakes those parts did not catch. Each was planted
the same way in a copy of the fixed tool, and the self test went red:

| planted mistake | what the self test said |
|---|---|
| graphs compared on the first bound only | red, 1 difference: Props line 45 `equivalent, want survived` |
| a temporal failure in a run that reached the cap trusted as caught | red, 10 differences: the `tlc.json` case `caught, want unbounded`; Props line 50 `rule, want unbounded`, with two extra mutants; rules 15, made 20, caught 17, of 18; the last line, and the line after `--resume` |
| an action property taken as ill-formed, not caught | red, 24 differences: two `tlc.json` cases (by name and by place); Props lines 27, 31, 38, 39, 40, 44 and 46 `ill-formed, want rule`, their drops and line 40's swap missing; rules 7, made 10, equivalent 0, caught 8, of 9; the two lines |
| a deadlock taken as ill-formed, not caught | red, 11 differences: the `tlc.json` case; Props lines 24 and 37 `ill-formed, want rule`, their drops missing; rules 12, made 16, caught 13, of 14; the two lines |
| `--resume` blind to the cfgs | red, 1 difference: the resume after a change of `small.cfg` was not refused, and ran no TLC |

In each row the planted tool's own line for Props began with `ok`. In
the first and last rows it was the same line as the fixed tool's: only
the self test showed the mistake.

## Choices where V5-62 says nothing

Each model's reading must repeat these, or say where it differs.

1. A site whose drop is ill-formed or unbounded is **not a rule**: no
   property failed (DEV-10 (c)). So a guard that only keeps an index in
   range gets no mutants.
2. A site whose drop ended **tlc-failed or timeout is unfinished**, not
   "not a rule": TLC checked no property, so the site may still be one.
   While any live site's ablation ends that way, the tool prints no `ok`
   line. The line starts `FAIL` and names each such line, so the run is
   made again with more time (`--limit`) or memory (`JAVA_MEM`).
3. Java's and TLC's own failures are **tlc-failed, never ill-formed**:
   the JVM not starting, memory or stack running out, a signal, an exit
   code TLC does not give for a spec it cannot evaluate. A stack overflow
   is one of them, though an endless recursion in the model makes one
   too: more stack may let a deep recursion end, and the tool cannot tell
   the two apart.
4. A flip or swap of a rule that is ill-formed, unbounded, times out or
   makes TLC fail stays in the denominator, not caught.
5. A rule's own drop is one of its mutants, and it is caught by
   construction. The bar is read on the whole score, drops included.
   The last line also gives the flips and swaps' own share, so a reader
   can see what the drops add.
6. A site on a line tagged `later` is dropped and run like the others,
   and its tag is **accepted only if that drop is equivalent** on every
   bound: then the frame never reaches it. Any other class (caught,
   survived, ill-formed, unbounded, timeout, tlc-failed) refuses the tag,
   and the last line starts `FAIL` and names the line. Every mutant a
   later site would have (drop, flips, swaps) is listed as frame-dead,
   not run, and counts in made and in frame-dead. "Rules" counts this
   slice's rules only.
7. A mutant runs on each bound until one catches it. An ill-formed,
   unbounded or timeout run on one bound does not stop the later bounds.
8. Equivalence compares the first states, the states and the steps on
   every bound. Stuttering steps are left out. Action names are not
   compared. Different distinct counts mean survived, with no graph.
9. Swaps are made only inside one update's ordered list (a sequence's
   appended entries, an EXCEPT's parts). Bullets are never swapped. A
   swap belongs to the list: it is made when the list's update, or any
   `Upd` mark in it, is a rule.
10. A failed `Assert`, a deadlock (when the cfg checks it), an
    invariant, an action property, a temporal property, a property broken
    by a first state, a false `ASSUME` and a false `POSTCONDITION` all
    count as caught, whether TLC names the property or gives its place. A
    temporal failure or a false `POSTCONDITION` in a run that hit the cap
    counts as unbounded: both read the whole graph, which the cap cut.
11. A tag covers the sites that start on its line and the comparisons
    on it; a tag on a line that goes on with an earlier site is refused.
    Text in a region that no site covers is not mutated, and is listed
    as a note: comparisons, primed variables (save `v' = v`), `IF`
    conditions, `CASE`, `LET` definitions, and calls of actions defined
    outside the regions. A bullet whose item is a list of bullets is not
    a site; its inner bullets are.
12. The cap is per bound: the factor times the model's own distinct
    states there, with one worker so the cut is fixed.
