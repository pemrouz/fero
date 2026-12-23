#!/usr/bin/env python3
"""Plant each mistake of mutants.txt in a copy of the model, and run TLC.

Stage 3: the named stream plants and the need probes, on the candidates
that survive stage 1.  Stage 4: the one-line mistakes, on the pick and the
runner-up only.  README.md beside this file fixes both ("Planted mistakes",
"Reading, fixed before the run").

The catch rule, the same for every kind: a mistake is caught by a property
of its row, on a run where that property holds on the unplanted model for
that candidate.  So each planted run checks only the row's properties that
hold unplanted there; any of them that fails is a catch.  Which properties
hold unplanted is read from results/runs.txt (stages 1 and 2); where a run
there stopped at its first failing property, the others are found by
running the unplanted model again without it, and kept in
results/base.json.

Properties a row may name:
  Once InOrder SlotSeq OneRun OkTrue NoFalseSkip NoStuck   the safety runs
      (OneRun reads OneRunPerNumber in the worlds with Retry, as the page says)
  DoorTrue NoFalseSkipOwn OkOwnNumber NoLostOk DoorRests   the five the owed
      run adds, in the safety runs of kag-c0b and kag-c0r only
  OneRunPerNumber   the worlds with Retry
  CanFinish         the live runs (TLC writes the graph, agef.py walks it)
  NestDone          NoStuck on the nested worlds, and the live runs
                    nest-live and chain-live
  O1Def             the order runs
  safety            any of the safety properties, CanFinish included

The places a row runs on (mutants.txt, column "where"):
  worlds   the worlds (the page's twelve and revive), with rechain (the pick's way after unknown);
           for kag-c0b and kag-c0r also the owed run's eight new worlds
  resend   the resend runs rs-crash, rs-loss, rs-other
  live     the live runs live, nest-live, chain-live, retry-live
  or a list of run names.
A need probe's "where" may hold a "|": what is left of it decides whether
its rule counts (the pick's way after unknown); what is right of it is run
only for the record, and only if the left part did not catch it.  A need
probe may switch off two rules at once: its rule, old text and new text then
hold two parts joined by " && ".  The one-line mistakes use the "|" too: left
of it is the pick's way after unknown (the worlds with rechain and the live
runs), right of it the resend runs.  A one-line mistake's catch counts on any
run of the model, the resend runs included, so the stage 4 rate is given both
ways: on the pick's way only, and on any run.

NOT_APPLY below names the (plant, candidate) pairs a named plant does not
apply to, by a reading taken after the run, with the reason.  They are not
run, and are reported "n/a".

The owed run (V5-44 item 3; README, "The owed run") runs kag-c0 again in
two frames, under two names: kag-c0b, as built (the judged frame), and
kag-c0r, as run (the record frame).  BASE maps each to kag-c0, so a row
that names kag-c0 applies to both.  As built, only the judged runs are run
(JUDGED_ONLY: no resend run), the pairs of NOT_APPLY's owed part do not
apply, and the rows of WIDEN are read with OkTrue added.  mutants.md keeps
the record's parts as they were and gives the owed run parts of its own.

Environment: TLA_JAR (the tla2tools jar), WORK (a scratch folder, default
./target/work), HEAVY (an optional wrapper command), LIMIT (seconds one run
may take, default 900), WORKERS (TLC workers, default 2), JOBS (runs side
by side, default 1), HEAP (default 3g), BUDGET (stage 4: seconds of runs in
all, default 14400, the page's 4 hours), PICK (stage 4: the pick and the
runner-up, for example PICK="kbg-c0 kag-c0"), RESUME (the WORK folder of a
stage that stopped: a run it already made is read back from there, not made
again, when its planted model and its cfg are the same as now; a live run is
always made again, since the walk's verdict is not in TLC's output).

Each result is written to results/mutants.json as soon as it is known, so a
stage that stops keeps what it found.  That file is not in git, so only
--report writes mutants.md, once the file holds every stage's rows.  misses.txt
beside this file explains each one-line mistake that is not caught; --report
puts it in mutants.md.

Usage: mutate.py stage3 CAND... [--only ID...]
                                    the plants and need probes on these candidates
       mutate.py stage4 [id ...]    the one-line mistakes (or the named ids) on $PICK
       mutate.py --check            only check that every line plants on one line, and parses
       mutate.py --report           write results/mutants.md again from mutants.json
Prints one line per mistake and candidate: "ok ..." or "WRONG ..." (a named
plant not caught, or a run that stopped with an error or past LIMIT).
"""
import json, os, re, shutil, signal, subprocess, sys, threading, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.path.abspath(os.environ.get("WORK", "./target/work"))
JAR = os.environ.get("TLA_JAR", "tla2tools.jar")
HEAVY = os.environ.get("HEAVY", "").split()
LIMIT = int(os.environ.get("LIMIT", "900"))
WORKERS = os.environ.get("WORKERS", "2")
JOBS = int(os.environ.get("JOBS", "1"))
HEAP = os.environ.get("HEAP", "3g")
BUDGET = int(os.environ.get("BUDGET", "14400"))
RESUME = os.environ.get("RESUME", "")
RESULTS = os.path.join(HERE, "results")
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import agef

CANDS = ["ka-c0", "ka-c1", "kag-c0", "kah-c0", "kbg-c0", "kbh-c0", "kbg-c1", "kbh-c1",
         "kag-c0b", "kag-c0r"]
# The owed run (README, "The owed run"): kag-c0 again, under two names, one
# per frame (configs.py writes the frame into their cfgs).  Each is kag-c0.
OWED = {"kag-c0b", "kag-c0r"}
BASE = {"kag-c0b": "kag-c0", "kag-c0r": "kag-c0"}
# As built only the judged runs count, so the resend runs are not run
# (README, "The owed run", section 1).
JUDGED_ONLY = {"kag-c0b"}
# The worlds, small first (stage 1's counts), then the other runs.
WORLDS = ["core", "nest", "pipe", "other", "chain", "crash", "loss", "part", "revive", "dup",
          "nest-pipe", "retry", "nest-cross"]
NESTED = ["nest", "nest-pipe", "nest-cross", "chain"]
# The owed run's eight new worlds (configs.py), small first; for the owed names only.
NEW_WORLDS = ["wnest", "wnx", "wnest-crash", "loss-dup", "revive-dup", "loss-c2", "retry-c2",
              "wnx-crash"]
RESEND = ["rs-crash", "rs-loss", "rs-other"]
LIVE = ["live", "nest-live", "chain-live", "retry-live"]
SAFETY = ["Once", "InOrder", "SlotSeq", "OneRun", "OneRunPerNumber", "OkTrue",
          "NoFalseSkip", "NoStuck",
          # the five the owed run adds; only the owed names' cfgs hold them
          "DoorTrue", "NoFalseSkipOwn", "OkOwnNumber", "NoLostOk", "DoorRests"]
MODULES = ["CallStream.tla", "CallStreamLive.tla", "CallStreamReach.tla"]
lock = threading.Lock()

# Named plants that do not apply to a candidate, by a reading taken after the
# run (mutants.txt says why too).
S08_NA = ("switching the client wait off gives this candidate's C0 twin, state for "
          "state on ten worlds; its kernel side keeps the order, so here the wait is a "
          "defining rule, not a mistake")
NOT_APPLY = {("s08", "kbg-c1"): S08_NA + " (kbg-c0)",
             ("s08", "kbh-c1"): S08_NA + " (kbh-c0)"}
# The owed run, as built, by the reading fixed before it (README, "The owed
# run", section 1): a mistake applies to a frame when its line is part of
# that frame's text, and a line that carries a rule the frame switches off
# is not.
BUILT_OFF = "the frame as built already switches this rule off"
TABLE_LINE = ("its line is a table line (new:call.table), which the frame as built switches "
              "off: not part of kag-c0 as slice 1 builds it (README, The owed run, section 1)")
NOT_APPLY.update({(i, "kag-c0b"): BUILT_OFF for i in ("s06", "s18", "s17s06", "s17s18")})
NOT_APPLY.update({(i, "kag-c0b"): TABLE_LINE for i in ("m34", "m64")})

# Widened rows (README, "The owed run", section 1).  The rows of s05 and s10
# were written for the model as run.  As built, each plant is seen only by
# OkTrue (s05 on retry, s10 on dup), so as built only, their rows are read
# with OkTrue added, and the report marks them widened.
WIDEN = {("s05", "kag-c0b"): ["OkTrue"], ("s10", "kag-c0b"): ["OkTrue"]}

# Stage 4 ran twice, so mutants.md has a part, with its own rate, for each:
# on the pick and the runner-up, and later on kag-c0, the form the owner took
# after the run (V5-44).  A candidate named in neither gets a part of its own.
STAGE4_PARTS = [(["ka-c1", "kbg-c0"], "On the pick and the runner-up."),
                (["kag-c0"], "On `kag-c0`, the form the owner took after the run (V5-44), "
                             "run on its own after the pick and the runner-up."),
                # The owed run (README, "The owed run"), on the changed model.
                (["kag-c0b"], "The owed run, as built (judged): `kag-c0` with the rules slice 1 "
                              "writes, the table of running calls off and a call's `skipped` read "
                              "as `ok` (README, \"The owed run\", section 1). The judged runs: the "
                              "13 worlds and the 8 new worlds with rechain (the pick's way after "
                              "`unknown`), each with every safety property and the five; their "
                              "`O1Def` runs; and the 4 live runs. The resend runs are not run. "
                              "A pair is caught when a property of its row fails on a judged run "
                              "where it holds unplanted (E13). The pairs that do not apply in this "
                              "frame are listed below, with why. Equivalent pairs count in."),
                (["kag-c0r"], "The owed run, as run (the record frame), not judged: the same model "
                              "with the table of running calls and the reading of `skipped` on, "
                              "as stage 4 of the record ran it (README, \"The owed run\", section "
                              "1). Each mistake runs first on the pick's way (the 21 worlds with "
                              "rechain, their `O1Def` runs and the 4 live runs); one not caught "
                              "there runs on the 3 resend runs too. So the rate is given both "
                              "ways. Equivalent pairs count in.")]
# The pass lines, fixed before the owed run (README, "The owed run",
# section 1): name -> (pairs, the catches a pass needs).
PASS_LINE = {"kag-c0b": (50, 43), "kag-c0r": (52, 45)}
# A catch by a direct check is marked, and the figure without it is given.
DIRECT = ["DoorRests"]

# ---------------------------------------------------------------- mutants.txt

def rows_of(want=()):
    """Each line: id ; kind ; applies ; by ; where ; rule ; old ; new ; what"""
    out = []
    for line in open(os.path.join(HERE, "mutants.txt")):
        if not line.strip() or line.startswith("#"):
            continue
        f = [x.strip() for x in line.rstrip("\n").split(" ; ")]
        if len(f) != 9:
            raise SystemExit(f"mutants.txt: a line has {len(f)} fields, not 9: {line.strip()}")
        mid, kind, applies, by, where, rule, old, new, what = f
        if want and mid not in want:
            continue
        out.append(dict(id=mid, kind=kind, applies=applies, by=by.split(), where=where,
                        rule=rule, old=old, new=new, what=what))
    return out

def applies_to(row, cand):
    a = row["applies"].split()
    return a == ["all"] or cand in a or BASE.get(cand) in a

def tags(line):
    m = re.search(r"@(?:rule|keeps) (.*)$", line)
    return m.group(1).split() if m else []

def plant(row, folder):
    """Write the model with the one-line change (or, for a probe of two rules,
    the two one-line changes) into folder.  Returns the line numbers."""
    lines = open(os.path.join(HERE, "CallStream.tla")).read().split("\n")
    parts = [x.split(" && ") for x in (row["rule"], row["old"], row["new"])]
    if len({len(x) for x in parts}) != 1:
        raise SystemExit(f"{row['id']}: rule, old and new text have not the same number of parts")
    at = []
    for rule, old, new in zip(*parts):
        hits = [i for i, l in enumerate(lines) if rule in tags(l) and old in l]
        if len(hits) != 1:
            raise SystemExit(f"{row['id']} {rule}: the old text matches {len(hits)} marked lines, not 1")
        i = hits[0]
        if lines[i].count(old) != 1:
            raise SystemExit(f"{row['id']}: the old text is on its line more than once")
        lines[i] = lines[i].replace(old, new, 1)
        at.append(i + 1)
    os.makedirs(folder, exist_ok=True)
    open(os.path.join(folder, "CallStream.tla"), "w").write("\n".join(lines))
    for f in MODULES[1:] + ["agef.py"]:
        shutil.copy(os.path.join(HERE, f), folder)
    return at

# ---------------------------------------------------------------- one TLC run

def run(cmd, folder):
    """Run one TLC; on a timeout kill its whole process group."""
    p = subprocess.Popen(cmd, cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         text=True, start_new_session=True)
    try:
        out, _ = p.communicate(timeout=LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        out, _ = p.communicate()
        out += "\nTIMEOUT\n"
    return out

def cfg_of(cand, place):
    """The cfg made by configs.py for this candidate and place."""
    return f"{cand}-{place}"

def write_cfg(folder, cand, place, invs, tag):
    """Copy the place's cfg, with only the invariants named (none for a live run)."""
    src = open(os.path.join(HERE, cfg_of(cand, place) + ".cfg")).read().split("\n")
    keep = [l for l in src if not l.startswith("INVARIANTS")]
    if invs:
        at = keep.index("CHECK_DEADLOCK FALSE")
        keep.insert(at, "INVARIANTS " + " ".join(invs))
    name = f"{cand}-{place}--{tag}"
    open(os.path.join(folder, name + ".cfg"), "w").write("\n".join(keep))
    return name

def tlc(folder, cand, place, invs, tag):
    """One run.  place: a world, a resend run, a live run, or o1def-<world>."""
    live = place in LIVE
    module = "CallStreamLive" if live else "CallStream"
    name = write_cfg(folder, cand, place, [] if live else invs, tag)
    meta = os.path.join(folder, "meta-" + name)
    dot = os.path.join(folder, name + ".dot")
    shutil.rmtree(meta, ignore_errors=True)
    cmd = HEAVY + ["java", "-Xmx" + HEAP, "-XX:+UseParallelGC", "-cp", JAR, "tlc2.TLC",
                   "-noGenerateSpecTE", "-workers", WORKERS, "-metadir", meta, "-fp", "31"]
    if live:
        cmd += ["-dump", "dot", dot]
    cmd += ["-config", name + ".cfg", module + ".tla"]
    t0 = time.time()
    out = run(cmd, folder)
    secs = round(time.time() - t0)
    with open(os.path.join(folder, name + ".out"), "w") as f:
        f.write(out)
    shutil.rmtree(meta, ignore_errors=True)
    r = parse(out, place, invs, secs)
    if live and r["verdict"] == "pass":
        states, judged, goals, bad, _ = agef.check(dot)
        r.update(verdict="live" if not bad else "stuck", judged=judged, goals=goals,
                 cannot=len(bad))
    if os.path.exists(dot):
        os.remove(dot)
    return r

def parse(out, place, invs, secs):
    """What one TLC output says."""
    if "No error has been found" in out:
        verdict = "pass"
    elif "is violated" in out:
        verdict = "violated"
    elif "TIMEOUT" in out:
        verdict = "timeout"
    elif "Parsing or semantic analysis failed" in out:
        verdict = "parse"
    else:
        verdict = "error"
    m = re.search(r"Invariant (\w+) is violated", out)
    d = re.findall(r"(\d+) distinct states found", out)
    depth = len(re.findall(r"^State \d+:", out, re.M))
    return dict(place=place, invs=invs, verdict=verdict, inv=m.group(1) if m else None,
                distinct=int(d[-1]) if d else None, depth=depth, secs=secs)

def resumed(folder, cand, place, invs, tag):
    """A run that a stopped stage (RESUME) already made, read back, or None.
    Only when the planted model and the cfg are the same as now.  Live runs
    are made again: the walk's verdict is not in TLC's output."""
    if not RESUME or place in LIVE:
        return None
    old = os.path.join(RESUME, "mutants", tag)
    name = write_cfg(folder, cand, place, invs, tag)
    paths = [os.path.join(d, f) for d in (old, folder)
             for f in ("CallStream.tla", name + ".cfg")]
    out = os.path.join(old, name + ".out")
    if not all(os.path.exists(x) for x in paths + [out]):
        return None
    same = [open(paths[i]).read() == open(paths[i + 2]).read() for i in (0, 1)]
    if not all(same):
        return None
    text = open(out).read()
    if "TIMEOUT" in text or "No error has been found" not in text and "is violated" not in text:
        return None
    shutil.copy(out, os.path.join(folder, name + ".out"))
    secs = round(os.path.getmtime(out) - os.path.getmtime(os.path.join(old, name + ".cfg")))
    return dict(parse(text, place, invs, secs), resumed=True)

# ---------------------------------------------------------------- what holds unplanted

def read_runs():
    """results/runs.txt: cfg name -> (got, the property that failed, the cfg's invariants)."""
    out = {}
    path = os.path.join(RESULTS, "runs.txt")
    if not os.path.exists(path):
        return out
    for line in open(path):
        m = re.match(r"^(ok|WRONG) (\S+) (\S+): (\S+) \(want (\S+)\);.*?(?:; (\w+) fails)?$", line.strip())
        if m:
            out[m.group(3)] = (m.group(4), m.group(6))
    return out

def cfg_invs(cand, place):
    for l in open(os.path.join(HERE, cfg_of(cand, place) + ".cfg")):
        if l.startswith("INVARIANTS"):
            return l.split()[1:]
    return []

BASE_PATH = os.path.join(RESULTS, "base.json")

def load_base():
    return json.load(open(BASE_PATH)) if os.path.exists(BASE_PATH) else {}

def holds(cand, place, base, runs, log):
    """The properties that hold on the unplanted model for cand at place.
    For a live run: ["CanFinish"] or []; for an order run: ["O1Def"] or []."""
    key = f"{cand} {place}"
    with lock:
        if key in base:
            return base[key]["holds"]
    if place in LIVE:
        got = runs.get(cfg_of(cand, place), (None, None))[0]
        if got is None:
            r = tlc(os.path.join(WORK, "mutants", "base"), cand, place, [], "base")
            got = "live" if r["verdict"] == "live" else r["verdict"]
        h = ["CanFinish"] if got == "live" else []
        how = "runs.txt" if cfg_of(cand, place) in runs else "run again"
    elif place.startswith("o1def-"):
        got = runs.get(cfg_of(cand, place), (None, None))[0]
        if got is None:
            r = tlc(os.path.join(WORK, "mutants", "base"), cand, place, ["O1Def"], "base")
            got = r["verdict"]
        h = ["O1Def"] if got == "pass" else []
        how = "runs.txt"
    else:
        invs = cfg_invs(cand, place)
        got, bad = runs.get(cfg_of(cand, place), (None, None))
        fails, how = [], "runs.txt"
        if got == "pass":
            h = invs
        else:
            # Run the unplanted model again without each property that fails,
            # until the rest pass.
            folder = os.path.join(WORK, "mutants", "base")
            if got == "violated" and bad:
                fails.append(bad)
            how = "run again without " + (", ".join(fails) if fails else "nothing")
            while True:
                rest = [p for p in invs if p not in fails]
                if not rest:
                    break
                r = tlc(folder, cand, place, rest, "base")
                log(f"base {cand} {place} [{' '.join(rest)}]: {r['verdict']}"
                    + (f", {r['inv']} fails" if r["inv"] else "") + f"; {r['distinct']} distinct")
                if r["verdict"] == "violated":
                    fails.append(r["inv"])
                elif r["verdict"] == "pass":
                    break
                else:
                    raise SystemExit(f"the unplanted model stops on {cand} {place}: {r['verdict']}")
            h = [p for p in invs if p not in fails]
            how = "run again; fails: " + (", ".join(fails) if fails else "none")
    with lock:
        base[key] = dict(holds=h, how=how)
        if how != "runs.txt":
            os.makedirs(RESULTS, exist_ok=True)
            json.dump(base, open(BASE_PATH, "w"), indent=1, sort_keys=True)
    return h

# ---------------------------------------------------------------- plan of one row

def places(where, cand=None):
    out = []
    for w in where.split():
        if w == "worlds":
            out += WORLDS + (NEW_WORLDS if cand in OWED else [])
        else:
            out += {"resend": RESEND, "live": LIVE, "nested": NESTED}.get(w, [w])
    return out

def want_props(by, place):
    """The properties of the row that this place can check."""
    want = set()
    for b in by:
        if b == "safety":
            want |= set(SAFETY) | {"CanFinish"}
        elif b == "NestDone":
            want |= {"NoStuck", "CanFinish"} if place in NESTED + ["nest-live", "chain-live"] else set()
        elif b == "OneRun":
            want |= {"OneRun", "OneRunPerNumber"}
        else:
            want.add(b)
    if place in LIVE:
        return ["CanFinish"] if "CanFinish" in want else []
    return [p for p in SAFETY + ["O1Def"] if p in want]

def plan(row, cand, base, runs, log, where=None):
    """The runs for one row and candidate: (place, properties that hold)."""
    out = []
    for place in places(where if where is not None else row["where"], cand):
        if place in RESEND and cand in JUDGED_ONLY:
            continue            # as built, only the judged runs are run
        props = want_props(row["by"], place)
        if not props:
            continue
        if props == ["O1Def"] or "O1Def" in props:
            # the order runs are their own runs (TLC stops at the first property)
            o = "o1def-" + place
            if place in WORLDS + NEW_WORLDS and holds(cand, o, base, runs, log):
                out.append((o, ["O1Def"]))
            props = [p for p in props if p != "O1Def"]
            if not props:
                continue
        h = holds(cand, place, base, runs, log)
        use = [p for p in props if p in h]
        if use:
            out.append((place, use))
    return out

# ---------------------------------------------------------------- run one row

def run_row(row, cand, base, runs, log, budget=None):
    folder = os.path.join(WORK, "mutants", row["id"])
    res = dict(id=row["id"], kind=row["kind"], cand=cand, rule=row["rule"], what=row["what"],
               by_row=" ".join(row["by"]), caught=False, by=None, also=None, runs=[],
               unplanted=[])
    widen = WIDEN.get((row["id"], cand))
    if widen:
        row = dict(row, by=row["by"] + [p for p in widen if p not in row["by"]])
        res["widened"] = widen
    parts = row["where"].split("|")
    way, info = parts[0], (parts[1] if len(parts) > 1 else "")
    todo = plan(row, cand, base, runs, log, way)
    res["unplanted"] = [f"{p}: {' '.join(i)}" for p, i in todo]
    if not todo:
        res["by"] = "no run: no property of its row holds unplanted where it can show"
        return res
    for place, invs in todo:
        if budget is not None and budget["left"] <= 0:
            res["by"] = "not run: the time for stage 4 ran out"
            res["notrun"] = True
            return res
        r = resumed(folder, cand, place, invs, row["id"]) or tlc(folder, cand, place, invs, row["id"])
        res["runs"].append(r)
        if budget is not None:
            with lock:
                budget["left"] -= r["secs"]
        if r["verdict"] == "violated":
            res.update(caught=True, by=f"{r['inv']} on {place.replace('o1def-', '')}"
                       f" ({r['distinct']} distinct states, trace of {r['depth']} states)")
            break
        if r["verdict"] == "stuck":
            res.update(caught=True, by=f"CanFinish on {place} ({r['cannot']} of "
                       f"{r['judged']} judged states cannot finish)")
            break
        if r["verdict"] in ("error", "timeout", "parse"):
            res.setdefault("stopped", []).append(f"{place}: {r['verdict']}")
        if r["verdict"] == "parse":
            break               # the planted model does not parse: no run can go on
    if not res["caught"] and info:
        for place, invs in plan(row, cand, base, runs, log, info):
            r = tlc(folder, cand, place, invs, row["id"] + "-info")
            res["runs"].append(dict(r, info=True))
            if r["verdict"] in ("violated", "stuck"):
                what = r["inv"] or "CanFinish"
                res["also"] = f"{what} on {place} ({r['distinct']} distinct states)"
                break
    return res

def line_of(res):
    kind = {"plant": "plant", "need": "need probe", "line": "mistake"}[res["kind"]]
    if res.get("na"):
        return f"ok {kind} {res['id']} {res['cand']}: n/a: {res['na']}"
    if res["caught"]:
        msg = f"caught by {res['by']}"
    elif res["kind"] == "line" and res.get("also"):
        msg = f"not caught on the pick's way; caught on a resend run: {res['also']}"
    else:
        msg = "not caught" + (f" ({res['by']})" if res["by"] else "")
        if res.get("also"):
            msg += f"; for the record, outside the pick's way: {res['also']}"
    if res.get("widened"):
        msg += "; its row widened as built: " + " ".join(res["widened"])
    if res.get("stopped"):
        msg += "; stopped: " + ", ".join(res["stopped"])
    bad = (res["kind"] == "plant" and not res["caught"]) or res.get("stopped")
    return f"{'WRONG' if bad else 'ok'} {kind} {res['id']} {res['cand']}: {msg}"

# ---------------------------------------------------------------- the stages

def stage(rows, cands, budget=None):
    os.makedirs(os.path.join(WORK, "mutants", "base"), exist_ok=True)
    for f in MODULES + ["agef.py"]:
        shutil.copy(os.path.join(HERE, f), os.path.join(WORK, "mutants", "base"))
    for row in rows:
        plant(row, os.path.join(WORK, "mutants", row["id"]))
    base, runs = load_base(), read_runs()
    def log(s):
        with lock:
            print(s, flush=True)
    jobs = [(row, c) for row in rows for c in cands
            if applies_to(row, c) and (row["id"], c) not in NOT_APPLY]
    results = []
    for row in rows:
        for c in cands:
            if applies_to(row, c) and (row["id"], c) in NOT_APPLY:
                res = dict(id=row["id"], kind=row["kind"], cand=c, rule=row["rule"],
                           what=row["what"], by_row=" ".join(row["by"]), caught=False,
                           by=None, also=None, runs=[], unplanted=[],
                           na=NOT_APPLY[(row["id"], c)])
                log(line_of(res))
                results.append(res)
    def one(job):
        res = run_row(job[0], job[1], base, runs, log, budget)
        log(line_of(res))
        with lock:
            save([res])
        return res
    with ThreadPoolExecutor(max_workers=JOBS) as ex:
        results += list(ex.map(one, jobs))
    save(results)
    return results

def save(rows):
    os.makedirs(RESULTS, exist_ok=True)
    path = os.path.join(RESULTS, "mutants.json")
    old = {}
    if os.path.exists(path):
        old = {(r["id"], r["cand"]): r for r in json.load(open(path))}
    old.update({(r["id"], r["cand"]): r for r in rows})
    allrows = [old[k] for k in sorted(old)]
    json.dump(allrows, open(path, "w"), indent=1)

# The groups of mutants.md.
STAGE3_GROUPS = [("plant", "Named stream plants (stage 3)",
                  "Each must be caught for every surviving candidate it applies to. "
                  "One not caught means the model is too weak (the reading)."),
                 ("need", "Need probes (stage 3)",
                  "A catch on the pick's way after `unknown` (rechain: the thirteen worlds and the "
                  "live runs) shows the rule needed, so it counts; no catch there shows it is not "
                  "needed, so it is not written. Runs outside that way are for the record only.")]
# The same groups in the owed run (README, "The owed run", section 1).
OWED_STAGE3 = {
    "plant": ("As built (`kag-c0b`), each named plant that applies must be caught by its row on "
              "a judged run; the rows of s05 and s10 are read with `OkTrue` added, as built only "
              "(marked widened). As run (`kag-c0r`), the record's rules hold, unwidened. One not "
              "caught means the model is too weak (the reading)."),
    "need": ("As built, s17 must be caught, and s06, s18, s17s06 and s17s18 do not apply: the "
             "frame already switches their rules off. As run, as in the record: a catch on the "
             "pick's way after `unknown` (the 21 worlds with rechain and the live runs) counts; "
             "runs outside that way are for the record only."),
}
LINE_TITLE = "One-line mistakes (stage 4)"
LINE_TEXT = ("85 % must be caught (DEV-03), each miss "
             "explained. A catch counts on any run of the model, the resend runs "
             "included. Each mistake is run first on the pick's way after `unknown` "
             "(rechain: the thirteen worlds and the live runs); one not caught there is "
             "run on the resend runs too. So the rate is given both ways.")

def report(rows):
    """Write mutants.md: the record's parts first, made only from the
    record's candidates, so they stay as they were; then the owed run's."""
    rec = [r for r in rows if r["cand"] not in OWED]
    owed = [r for r in rows if r["cand"] in OWED]
    with open(os.path.join(RESULTS, "mutants.md"), "w") as f:
        f.write("# Planted mistakes\n\nMade by `mutate.py` from `mutants.txt`. A mistake is caught "
                "by a property of its row, on a run where that property holds on the unplanted "
                "model for that candidate (README, \"Planted mistakes\"). \"Holds unplanted\" is "
                "read from `runs.txt`, or found again and kept in `base.json`. Each cell names the "
                "first catch; runs stop there.\n")
        stage3_part(f, rec)
        stage4_part(f, rec)
        base = load_base()
        rb = {k: v for k, v in base.items() if k.split()[0] not in OWED}
        if rb:
            f.write("\n## Found again on the unplanted model\n\nWhere a run of stage 2 stopped at "
                    "its first failing property, the others were run again without it.\n\n"
                    "| candidate and run | holds unplanted | how |\n|---|---|---|\n")
            for k in sorted(rb):
                if rb[k]["how"] != "runs.txt":
                    f.write(f"| {k} | {' '.join(rb[k]['holds']) or 'none'} | {rb[k]['how']} |\n")
        if not owed:
            return
        stage3_part(f, owed, owed=True)
        stage4_part(f, owed)
        ob = [k for k in sorted(base) if k.split()[0] in OWED and base[k]["how"] != "runs.txt"]
        if ob:
            f.write("\n## Found again on the unplanted model: the owed run\n\nWhere a run of stage "
                    "2 stopped at its first failing property, the others were run again without "
                    "it.\n\n| candidate and run | holds unplanted | how |\n|---|---|---|\n")
            for k in ob:
                f.write(f"| {k} | {' '.join(base[k]['holds']) or 'none'} | {base[k]['how']} |\n")

def stage3_part(f, rows, owed=False):
    """The stage 3 parts of mutants.md: the record's, or (owed) the owed run's."""
    def secs(r):
        return sum(x["secs"] for x in r["runs"])
    s3 = [r for r in rows if r["kind"] in ("plant", "need")]
    # One line per mistake, one column per candidate: where it was first caught.
    cands = [c for c in CANDS if any(r["cand"] == c for r in (s3 if owed else rows))]
    on = f" on {', '.join(cands)}" if owed else ""
    ids = sorted({r["id"] for r in s3})
    if ids:
        if owed:
            f.write(f"\n## Stage 3 at a glance{on}\n\nThe owed run (README, \"The owed run\"), on "
                    "the changed model: `kag-c0b` is `kag-c0` as built, `kag-c0r` as run. The "
                    "first catch of each named plant and need probe per frame: the property and "
                    "the run. \"-\" means it does not apply; \"n/a\" that it does not apply in "
                    "that frame, by the reading fixed before the run (below). A catch on a resend "
                    "run is outside the pick's way after `unknown`; as built no resend run is "
                    "run.\n\n")
        else:
            f.write("\n## Stage 3 at a glance\n\nThe first catch of each named plant and need probe "
                    "per candidate: the property and the run. \"-\" means it does not "
                    "apply; \"n/a\" that it does not apply by a reading taken after the run "
                    "(below). A catch on a resend run is outside the pick's way after `unknown`.\n\n")
        f.write("| id | kind | " + " | ".join(cands) + " |\n|---|---|" + "---|" * len(cands) + "\n")
        by = {(r["id"], r["cand"]): r for r in s3}
        for i in ids:
            kind = next(r["kind"] for r in s3 if r["id"] == i)
            cells = []
            for c in cands:
                r = by.get((i, c))
                if r is None:
                    cells.append("-")
                elif r.get("na"):
                    cells.append("n/a")
                elif r["caught"]:
                    cells.append(r["by"].split(" (")[0].replace(" on ", ", ")
                                 + (" (widened row)" if r.get("widened") else ""))
                else:
                    cells.append("**not caught**" if kind == "plant" else "not caught")
            f.write(f"| {i} | {kind} | " + " | ".join(cells) + " |\n")
    for kind, title, text in STAGE3_GROUPS:
        part = [r for r in s3 if r["kind"] == kind]
        if not part:
            continue
        na = [r for r in part if r.get("na")]
        part = [r for r in part if not r.get("na")]
        n = sum(r["caught"] for r in part)
        f.write(f"\n## {title}{on}: {n} of {len(part)} caught"
                + (f" ({len(na)} more n/a)" if na else "")
                + f"\n\n{OWED_STAGE3[kind] if owed else text}\n\n")
        f.write("| id | candidate | rule | the mistake | its row | caught by | runs |\n"
                "|---|---|---|---|---|---|---|\n")
        for r in part:
            by = r["by"] if r["caught"] else ("**not caught**" + (f": {r['by']}" if r["by"] else ""))
            if r.get("also"):
                by += f"; for the record, outside the pick's way: {r['also']}"
            if r.get("stopped"):
                by += "; stopped: " + ", ".join(r["stopped"])
            row = r["by_row"] + (f" (widened as built: {' '.join(r['widened'])})"
                                 if r.get("widened") else "")
            f.write(f"| {r['id']} | {r['cand']} | `{r['rule']}` | {r['what']} | {row} | "
                    f"{by} | {len(r['runs'])}, {secs(r)} s |\n")
        if na:
            f.write("\nNot applied, by the reading fixed before the run (README, \"The owed run\", "
                    "section 1):\n\n" if owed else
                    "\nNot applied, by a reading taken after the run:\n\n")
            for r in na:
                f.write(f"- {r['id']} on {r['cand']}: {r['na']}.\n")

def stage4_part(f, rows):
    """The stage 4 parts of mutants.md, one per group of stage4_parts."""
    part = [r for r in rows if r["kind"] == "line"]
    na = [r for r in part if r.get("na")]
    part = [r for r in part if not r.get("na")]
    for k, (cs, who) in enumerate(stage4_parts(part)):
        owed = any(c in OWED for c in cs)
        first = k == 0 and not owed
        line_part(f, LINE_TITLE if first else f"{LINE_TITLE} on {', '.join(cs)}",
                  who if owed else who + " " + LINE_TEXT, [r for r in part if r["cand"] in cs],
                  "" if first else f": {', '.join(cs)}", [r for r in na if r["cand"] in cs])

def rates(part):
    """(caught on the pick's way, caught on any run, pairs not run, pairs run)"""
    ran = [r for r in part if not r.get("notrun")]
    way = sum(r["caught"] for r in ran)
    anyrun = sum(r["caught"] or bool(r.get("also")) for r in ran)
    return way, anyrun, len(part) - len(ran), len(ran)

def pct(n, d):
    return f"{100 * n / d:.1f} %" if d else "-"

def read_misses():
    """misses.txt: id ; candidate ; class ; why (one line per miss)."""
    out = {}
    path = os.path.join(HERE, "misses.txt")
    if not os.path.exists(path):
        return out
    for line in open(path):
        if not line.strip() or line.startswith("#"):
            continue
        f = [x.strip() for x in line.rstrip("\n").split(" ; ")]
        if len(f) != 4:
            raise SystemExit(f"misses.txt: a line has {len(f)} fields, not 4: {line.strip()}")
        out[(f[0], f[1])] = (f[2], f[3])
    return out

def stage4_parts(part):
    """The groups of candidates that stage 4 ran on together: (candidates, who)."""
    have = [c for c in CANDS if any(r["cand"] == c for r in part)]
    out = [([c for c in cs if c in have], who) for cs, who in STAGE4_PARTS]
    out = [(cs, who) for cs, who in out if cs]
    named = {c for cs, _ in STAGE4_PARTS for c in cs}
    out += [([c], f"On `{c}`.") for c in have if c not in named]
    return out

def direct(text):
    """A catch (the "by" or "also" text) made by a direct check."""
    return bool(text) and text.split(" on ")[0] in DIRECT

def need_of(pairs):
    """85 % of the pairs, rounded up."""
    return (85 * pairs + 99) // 100

def line_part(f, title, text, part, tag="", na=()):
    """The stage 4 part of mutants.md for one group of candidates.  tag is
    added to its sub-headings (empty for the first group).  na: the pairs of
    these candidates that do not apply (the owed run)."""
    way, anyrun, notrun, ran = rates(part)
    cands = [c for c in CANDS if any(r["cand"] == c for r in part)]
    owed = any(c in OWED for c in cands)
    built = all(c in JUDGED_ONLY for c in cands)
    # The owed run counts a pair not run in the time as not caught (README,
    # "The owed run", section 5), so its figures are over every pair.
    den = len(part) if owed else ran
    f.write(f"\n## {title}: {way} of {den} caught on the pick's way, {anyrun} of {den} on any run"
            f"\n\n{text}\n\n")
    total = [] if len(cands) == 1 else ["both" if len(cands) == 2 else "all"]
    f.write("| | " + " | ".join(cands + total) + " |\n|---|" + "---|" * (len(cands) + len(total)) + "\n")
    cols = [[r for r in part if r["cand"] == c] for c in cands] + ([part] if total else [])
    for label, k in (("pairs run", 3), ("caught on the pick's way", 0), ("caught on any run", 1)):
        cells = []
        for col in cols:
            x = rates(col)
            d = len(col) if owed else x[3]      # the owed run: over every pair, as above
            cells.append(str(x[k]) if k == 3 else f"{x[k]} ({pct(x[k], d)})")
        f.write(f"| {label} | " + " | ".join(cells) + " |\n")
    if notrun:
        f.write(f"| not run in the time | " + " | ".join(str(rates(c)[2]) for c in cols) + " |\n")
    f.write(f"\nThe bar is 85 % (DEV-03). On the pick's way: {pct(way, den)}; on any run: "
            f"{pct(anyrun, den)}.\n")
    if owed and len(cands) == 1:
        pairs, need = PASS_LINE[cands[0]]
        def verdict(n):
            return "a pass" if n >= need else f"short by {need - n}"
        f.write(f"\nThe pass line, fixed before the run (README, \"The owed run\", section 1): "
                f"{need} of {pairs} pairs caught"
                + (" on the judged runs" if built else ", on the pick's way and on any run alike")
                + ". A pair not run in the time counts as not caught. Here: "
                + (f"{way} ({verdict(way)})." if built else
                   f"{way} on the pick's way ({verdict(way)}), {anyrun} on any run ({verdict(anyrun)})."))
        if den != pairs:
            f.write(f" **This part has {den} pairs, not the {pairs} fixed before the run.**")
        f.write("\n")
        dway = [r for r in part if r["caught"] and direct(r["by"])]
        dany = dway + [r for r in part if not r["caught"] and direct(r.get("also"))]
        if dany:
            f.write(f"\nCaught by a direct check ({', '.join(DIRECT)}; README, \"The owed run\", "
                    f"section 1), marked so below: {', '.join(r['id'] for r in dany)}. Without "
                    f"those catches: {way - len(dway)} of {den} on the pick's way "
                    f"({pct(way - len(dway), den)}), {anyrun - len(dany)} of {den} on any run "
                    f"({pct(anyrun - len(dany), den)}).\n")
    nruns = sum(len(r["runs"]) for r in part)
    nsecs = sum(x["secs"] for r in part for x in r["runs"])
    f.write(f"\n{nruns} runs of TLC, {nsecs} s of runs summed (the page allows {BUDGET} s); "
            f"{notrun} pairs not run in that time.")
    # m69 and m70 belong to the owed run alone, and n/a pairs are listed below.
    owed_only = {r["id"] for r in rows_of() if r["kind"] == "line"
                 and set(r["applies"].split()) <= OWED}
    off = sorted({r["id"] for r in rows_of() if r["kind"] == "line"} - {r["id"] for r in part}
                 - {r["id"] for r in na} - (set() if owed else owed_only))
    if off and len(cands) == 1:
        f.write(f" {', '.join(off)} are not live on {cands[0]}, so they are not run here.")
    elif off:
        f.write(f" {', '.join(off)} are live on neither {' nor '.join(cands)}, so they are not run here.")
    f.write("\n")
    if na:
        f.write("\nNot applied in this frame, by the reading fixed before the run (README, \"The "
                "owed run\", section 1); they are not run and not counted:\n\n")
        for r in na:
            f.write(f"- {r['id']} on {r['cand']}: {r['na']}.\n")
    mark = " (by a direct check)"
    # one line per mistake, one column per candidate
    ids = sorted({r["id"] for r in part})
    by = {(r["id"], r["cand"]): r for r in part}
    f.write(f"\n### Stage 4 at a glance{tag}\n\nThe first catch per candidate: the property and the "
            "run. \"-\" means the line is not live for that candidate.\n\n")
    f.write("| id | rule | " + " | ".join(cands) + " |\n|---|---|" + "---|" * len(cands) + "\n")
    for i in ids:
        cells = []
        for c in cands:
            r = by.get((i, c))
            if r is None:
                cells.append("-")
            elif r.get("notrun"):
                cells.append("not run")
            elif r["caught"]:
                cells.append(r["by"].split(" (")[0].replace(" on ", ", ")
                             + (mark if owed and direct(r["by"]) else ""))
            elif r.get("also"):
                cells.append(r["also"].split(" (")[0].replace(" on ", ", ") + " (resend)"
                             + (mark if owed and direct(r["also"]) else ""))
            else:
                cells.append("**not caught**")
        rule = next(r["rule"] for r in part if r["id"] == i)
        f.write(f"| {i} | `{rule}` | " + " | ".join(cells) + " |\n")
    # each miss, explained
    misses = read_misses()
    miss = [r for r in part if not r["caught"] and not r.get("notrun")]
    if miss:
        if owed:
            written = "as built (`kag-c0b`)"
        else:
            written = f"as {', '.join(cands)} would be built" if tag else "as the pick is written"
        more = ("*dead in slice 1's frame* (the line acts only in a state that no judged run of "
                "the frame reaches, though a run outside the frame shows it acting), *acts, no "
                "harm seen* (the line changes the states, and no required property fails), "
                if owed else "")
        resend = ("No resend run is run in this frame." if built else
                  "A mistake caught on a resend run counts as caught on any run; its row "
                  "still says why the pick's way does not see it.")
        f.write(f"\n### Each mistake not caught on the pick's way, explained{tag}\n\n"
                "Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a "
                "property can see differs), *dead on these worlds* (the line acts only in a state "
                "no world reaches; the world that would reach it is named), "
                f"{more}*bound* (a world has "
                "the ingredients, but a constant is too small), *the property does not look* "
                "(the harm is real, but no required property reads it), *model gap* (fixed, or "
                "open), *covered by a rule not written* (only a rule that counts.md leaves "
                f"unwritten hides it; with that rule off, {written}, a required "
                f"property catches it). {resend}\n\n")
        f.write("| id | candidate | the mistake | caught on a resend run | class | why |\n"
                "|---|---|---|---|---|---|\n")
        tally = {}
        for r in miss:
            cls, why = misses.get((r["id"], r["cand"]), ("**not explained yet**", ""))
            also = r["also"] if r.get("also") else "no"
            f.write(f"| {r['id']} | {r['cand']} | {r['what']} | {also} | {cls} | {why} |\n")
            tally[cls] = tally.get(cls, 0) + 1
        still = [r for r in miss if not r.get("also")]
        f.write(f"\n{len(miss)} pairs are not caught on the pick's way; {len(miss) - len(still)} of "
                f"them are caught on a resend run, and {len(still)} on no run. By class: "
                + "; ".join(f"{k} {v}" for k, v in sorted(tally.items(), key=lambda x: -x[1]))
                + ".\n")
        eq = sum(1 for r in still if misses.get((r["id"], r["cand"]), ("",))[0] == "equivalent")
        if eq and owed:
            left = den - eq
            f.write(f"\nFor the record only (the bar counts every pair): leaving out the {eq} "
                    f"equivalent ones, which no property can tell apart in this frame, "
                    + (f"{way} of {left} are caught ({pct(way, left)})" if built else
                       f"{way} of {left} are caught on the pick's way ({pct(way, left)}) and "
                       f"{anyrun} of {left} on any run ({pct(anyrun, left)})")
                    + f"; 85 % of {left}, rounded up, is {need_of(left)}.\n")
        elif eq:
            f.write(f"\nFor the record only (the bar counts every pair): leaving out the {eq} "
                    f"equivalent ones, which no property can tell apart in the model as run, "
                    f"{anyrun} of {ran - eq} are caught on any run ({pct(anyrun, ran - eq)}).\n")
    # the full table
    f.write(f"\n### Every pair{tag}\n\n| id | candidate | rule | the mistake | caught by | runs |\n"
            "|---|---|---|---|---|---|\n")
    for r in part:
        if r.get("notrun"):
            by = "not run: the time for stage 4 ran out"
        elif r["caught"]:
            by = r["by"] + (mark if owed and direct(r["by"]) else "")
        elif r.get("also"):
            by = (f"not on the pick's way; on a resend run: {r['also']}"
                  + (mark if owed and direct(r["also"]) else ""))
        else:
            by = "**not caught**"
        if r.get("stopped"):
            by += "; stopped: " + ", ".join(r["stopped"])
        secs = sum(x["secs"] for x in r["runs"])
        f.write(f"| {r['id']} | {r['cand']} | `{r['rule']}` | {r['what']} | {by} | "
                f"{len(r['runs'])}, {secs} s |\n")

def main(argv):
    if argv[:1] == ["--check"]:
        bad = 0
        for row in rows_of():
            folder = os.path.join(WORK, "mutants", "check", row["id"])
            plant(row, folder)
            # the planted model must parse (the reach module extends it, so
            # parsing that one parses both)
            out = subprocess.run(["java", "-cp", JAR, "tla2sany.SANY", "CallStreamReach.tla"],
                                 cwd=folder, capture_output=True, text=True).stdout
            if "*** Errors" in out or "rror" in out.split("Semantic processing")[-1]:
                bad += 1
                print(f"{row['id']}: the planted model does not parse")
        print(f"every mistake plants on one marked line ({len(rows_of())} lines); "
              f"{bad} do not parse")
        return 1 if bad else 0
    if argv[:1] == ["--report"]:
        rows = json.load(open(os.path.join(RESULTS, "mutants.json")))
        report(rows)
        line = [r for r in rows if r["kind"] == "line" and not r.get("na")]
        for cs, _ in stage4_parts(line):
            part = [r for r in line if r["cand"] in cs]
            way, anyrun, _, ran = rates(part)
            if any(c in OWED for c in cs):
                ran = len(part)         # a pair not run counts as not caught
            print(f"one-line mistakes on {' '.join(cs)}: {way} of {ran} caught on the pick's way "
                  f"({pct(way, ran)}), {anyrun} of {ran} on any run ({pct(anyrun, ran)})")
        return 0
    if argv[:1] == ["stage3"]:
        args = argv[1:]
        ids = set(args[args.index("--only") + 1:]) if "--only" in args else set()
        cands = (args[:args.index("--only")] if "--only" in args else args) or CANDS
        rows = [r for r in rows_of(ids) if r["kind"] in ("plant", "need")]
        res = stage(rows, cands)
    elif argv[:1] == ["stage4"]:
        pick = os.environ.get("PICK", "").split()
        if not pick:
            print("WRONG stage 4: set PICK to the pick and the runner-up, for example "
                  "PICK=\"kbg-c0 kag-c0\"")
            return 1
        want = set(argv[1:])
        rows = [r for r in rows_of(want) if want or r["kind"] == "line"]
        budget = dict(left=BUDGET)
        res = stage(rows, pick, budget)
        notrun = [f"{r['id']} {r['cand']}" for r in res if r.get("notrun")]
        if notrun:
            print("not run in the time: " + ", ".join(notrun))
        line = [r for r in res if r["kind"] == "line" and not r.get("na")]
        if line:
            way, anyrun, _, ran = rates(line)
            if any(c in OWED for c in pick):
                ran = len(line)         # a pair not run counts as not caught
            print(f"one-line mistakes: {way} of {ran} caught on the pick's way ({pct(way, ran)}), "
                  f"{anyrun} of {ran} on any run ({pct(anyrun, ran)})")
    else:
        print(__doc__)
        return 1
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
