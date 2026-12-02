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
  OneRunPerNumber   the worlds with Retry
  CanFinish         the live runs (TLC writes the graph, agef.py walks it)
  NestDone          NoStuck on the nested worlds, and the live runs
                    nest-live and chain-live
  O1Def             the order runs
  safety            any of the safety properties, CanFinish included

The places a row runs on (mutants.txt, column "where"):
  worlds   the worlds (the page's twelve and revive), with rechain (the pick's way after unknown)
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
stage that stops keeps what it found.  misses.txt beside this file explains
each one-line mistake that is not caught; --report puts it in mutants.md.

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

CANDS = ["ka-c0", "ka-c1", "kag-c0", "kah-c0", "kbg-c0", "kbh-c0", "kbg-c1", "kbh-c1"]
# The worlds, small first (stage 1's counts), then the other runs.
WORLDS = ["core", "nest", "pipe", "other", "chain", "crash", "loss", "part", "revive", "dup",
          "nest-pipe", "retry", "nest-cross"]
NESTED = ["nest", "nest-pipe", "nest-cross", "chain"]
RESEND = ["rs-crash", "rs-loss", "rs-other"]
LIVE = ["live", "nest-live", "chain-live", "retry-live"]
SAFETY = ["Once", "InOrder", "SlotSeq", "OneRun", "OneRunPerNumber", "OkTrue",
          "NoFalseSkip", "NoStuck"]
MODULES = ["CallStream.tla", "CallStreamLive.tla", "CallStreamReach.tla"]
lock = threading.Lock()

# Named plants that do not apply to a candidate, by a reading taken after the
# run (mutants.txt says why too).
S08_NA = ("switching the client wait off gives this candidate's C0 twin, state for "
          "state on ten worlds; its kernel side keeps the order, so here the wait is a "
          "defining rule, not a mistake")
NOT_APPLY = {("s08", "kbg-c1"): S08_NA + " (kbg-c0)",
             ("s08", "kbh-c1"): S08_NA + " (kbh-c0)"}

# Stage 4 ran twice, so mutants.md has a part, with its own rate, for each:
# on the pick and the runner-up, and later on kag-c0, the form the owner took
# after the run (V5-44).  A candidate named in neither gets a part of its own.
STAGE4_PARTS = [(["ka-c1", "kbg-c0"], "On the pick and the runner-up."),
                (["kag-c0"], "On `kag-c0`, the form the owner took after the run (V5-44), "
                             "run on its own after the pick and the runner-up.")]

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
    return a == ["all"] or cand in a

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

def places(where):
    out = []
    for w in where.split():
        out += {"worlds": WORLDS, "resend": RESEND, "live": LIVE,
                "nested": NESTED}.get(w, [w])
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
    for place in places(where if where is not None else row["where"]):
        props = want_props(row["by"], place)
        if not props:
            continue
        if props == ["O1Def"] or "O1Def" in props:
            # the order runs are their own runs (TLC stops at the first property)
            o = "o1def-" + place
            if place in WORLDS and holds(cand, o, base, runs, log):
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
    report(allrows)

def report(rows):
    def secs(r):
        return sum(x["secs"] for x in r["runs"])
    with open(os.path.join(RESULTS, "mutants.md"), "w") as f:
        f.write("# Planted mistakes\n\nMade by `mutate.py` from `mutants.txt`. A mistake is caught "
                "by a property of its row, on a run where that property holds on the unplanted "
                "model for that candidate (README, \"Planted mistakes\"). \"Holds unplanted\" is "
                "read from `runs.txt`, or found again and kept in `base.json`. Each cell names the "
                "first catch; runs stop there.\n")
        groups = [("plant", "Named stream plants (stage 3)",
                   "Each must be caught for every surviving candidate it applies to. "
                   "One not caught means the model is too weak (the reading)."),
                  ("need", "Need probes (stage 3)",
                   "A catch on the pick's way after `unknown` (rechain: the thirteen worlds and the "
                   "live runs) shows the rule needed, so it counts; no catch there shows it is not "
                   "needed, so it is not written. Runs outside that way are for the record only."),
                  ("line", "One-line mistakes (stage 4)",
                   "85 % must be caught (DEV-03), each miss "
                   "explained. A catch counts on any run of the model, the resend runs "
                   "included. Each mistake is run first on the pick's way after `unknown` "
                   "(rechain: the thirteen worlds and the live runs); one not caught there is "
                   "run on the resend runs too. So the rate is given both ways.")]
        # One line per mistake, one column per candidate: where it was first caught.
        cands = [c for c in CANDS if any(r["cand"] == c for r in rows)]
        ids = sorted({r["id"] for r in rows if r["kind"] in ("plant", "need")})
        if ids:
            f.write("\n## Stage 3 at a glance\n\nThe first catch of each named plant and need probe "
                    "per candidate: the property and the run. \"-\" means it does not "
                    "apply; \"n/a\" that it does not apply by a reading taken after the run "
                    "(below). A catch on a resend run is outside the pick's way after `unknown`.\n\n")
            f.write("| id | kind | " + " | ".join(cands) + " |\n|---|---|" + "---|" * len(cands) + "\n")
            by = {(r["id"], r["cand"]): r for r in rows}
            for i in ids:
                kind = next(r["kind"] for r in rows if r["id"] == i)
                cells = []
                for c in cands:
                    r = by.get((i, c))
                    if r is None:
                        cells.append("-")
                    elif r.get("na"):
                        cells.append("n/a")
                    elif r["caught"]:
                        cells.append(r["by"].split(" (")[0].replace(" on ", ", "))
                    else:
                        cells.append("**not caught**" if kind == "plant" else "not caught")
                f.write(f"| {i} | {kind} | " + " | ".join(cells) + " |\n")
        for kind, title, text in groups:
            part = [r for r in rows if r["kind"] == kind]
            if not part:
                continue
            na = [r for r in part if r.get("na")]
            part = [r for r in part if not r.get("na")]
            n = sum(r["caught"] for r in part)
            if kind == "line":
                for k, (cs, who) in enumerate(stage4_parts(part)):
                    line_part(f, title if k == 0 else f"{title} on {', '.join(cs)}",
                              who + " " + text, [r for r in part if r["cand"] in cs],
                              "" if k == 0 else f": {', '.join(cs)}")
                continue
            f.write(f"\n## {title}: {n} of {len(part)} caught"
                    + (f" ({len(na)} more n/a)" if na else "") + f"\n\n{text}\n\n")
            f.write("| id | candidate | rule | the mistake | its row | caught by | runs |\n"
                    "|---|---|---|---|---|---|---|\n")
            for r in part:
                by = r["by"] if r["caught"] else ("**not caught**" + (f": {r['by']}" if r["by"] else ""))
                if r.get("also"):
                    by += f"; for the record, outside the pick's way: {r['also']}"
                if r.get("stopped"):
                    by += "; stopped: " + ", ".join(r["stopped"])
                f.write(f"| {r['id']} | {r['cand']} | `{r['rule']}` | {r['what']} | {r['by_row']} | "
                        f"{by} | {len(r['runs'])}, {secs(r)} s |\n")
            if na:
                f.write("\nNot applied, by a reading taken after the run:\n\n")
                for r in na:
                    f.write(f"- {r['id']} on {r['cand']}: {r['na']}.\n")
        base = load_base()
        if base:
            f.write("\n## Found again on the unplanted model\n\nWhere a run of stage 2 stopped at "
                    "its first failing property, the others were run again without it.\n\n"
                    "| candidate and run | holds unplanted | how |\n|---|---|---|\n")
            for k in sorted(base):
                if base[k]["how"] != "runs.txt":
                    f.write(f"| {k} | {' '.join(base[k]['holds']) or 'none'} | {base[k]['how']} |\n")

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

def line_part(f, title, text, part, tag=""):
    """The stage 4 part of mutants.md for one group of candidates.  tag is
    added to its sub-headings (empty for the first group)."""
    way, anyrun, notrun, ran = rates(part)
    f.write(f"\n## {title}: {way} of {ran} caught on the pick's way, {anyrun} of {ran} on any run"
            f"\n\n{text}\n\n")
    cands = [c for c in CANDS if any(r["cand"] == c for r in part)]
    total = [] if len(cands) == 1 else ["both" if len(cands) == 2 else "all"]
    f.write("| | " + " | ".join(cands + total) + " |\n|---|" + "---|" * (len(cands) + len(total)) + "\n")
    cols = [[r for r in part if r["cand"] == c] for c in cands] + ([part] if total else [])
    for label, k in (("pairs run", 3), ("caught on the pick's way", 0), ("caught on any run", 1)):
        cells = []
        for col in cols:
            x = rates(col)
            cells.append(str(x[k]) if k == 3 else f"{x[k]} ({pct(x[k], x[3])})")
        f.write(f"| {label} | " + " | ".join(cells) + " |\n")
    if notrun:
        f.write(f"| not run in the time | " + " | ".join(str(rates(c)[2]) for c in cols) + " |\n")
    f.write(f"\nThe bar is 85 % (DEV-03). On the pick's way: {pct(way, ran)}; on any run: "
            f"{pct(anyrun, ran)}.\n")
    nruns = sum(len(r["runs"]) for r in part)
    nsecs = sum(x["secs"] for r in part for x in r["runs"])
    f.write(f"\n{nruns} runs of TLC, {nsecs} s of runs summed (the page allows {BUDGET} s); "
            f"{notrun} pairs not run in that time.")
    off = sorted({r["id"] for r in rows_of() if r["kind"] == "line"} - {r["id"] for r in part})
    if off and len(cands) == 1:
        f.write(f" {', '.join(off)} are not live on {cands[0]}, so they are not run here.")
    elif off:
        f.write(f" {', '.join(off)} are live on neither {' nor '.join(cands)}, so they are not run here.")
    f.write("\n")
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
                cells.append(r["by"].split(" (")[0].replace(" on ", ", "))
            elif r.get("also"):
                cells.append(r["also"].split(" (")[0].replace(" on ", ", ") + " (resend)")
            else:
                cells.append("**not caught**")
        rule = next(r["rule"] for r in part if r["id"] == i)
        f.write(f"| {i} | `{rule}` | " + " | ".join(cells) + " |\n")
    # each miss, explained
    misses = read_misses()
    miss = [r for r in part if not r["caught"] and not r.get("notrun")]
    if miss:
        written = f"as {', '.join(cands)} would be built" if tag else "as the pick is written"
        f.write(f"\n### Each mistake not caught on the pick's way, explained{tag}\n\n"
                "Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a "
                "property can see differs), *dead on these worlds* (the line acts only in a state "
                "no world reaches; the world that would reach it is named), *bound* (a world has "
                "the ingredients, but a constant is too small), *the property does not look* "
                "(the harm is real, but no required property reads it), *model gap* (fixed, or "
                "open), *covered by a rule not written* (only a rule that counts.md leaves "
                f"unwritten hides it; with that rule off, {written}, a required "
                "property catches it). A mistake caught on a resend run counts as caught on any run; its row "
                "still says why the pick's way does not see it.\n\n")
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
        if eq:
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
            by = r["by"]
        elif r.get("also"):
            by = f"not on the pick's way; on a resend run: {r['also']}"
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
        line = [r for r in rows if r["kind"] == "line"]
        for cs, _ in stage4_parts(line):
            way, anyrun, _, ran = rates([r for r in line if r["cand"] in cs])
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
        line = [r for r in res if r["kind"] == "line"]
        if line:
            way, anyrun, _, ran = rates(line)
            print(f"one-line mistakes: {way} of {ran} caught on the pick's way ({pct(way, ran)}), "
                  f"{anyrun} of {ran} on any run ({pct(anyrun, ran)})")
    else:
        print(__doc__)
        return 1
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
