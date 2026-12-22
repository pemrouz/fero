#!/usr/bin/env python3
"""Reads the comparison's runs and gives what FRAME.md's rule says of them.

  python3 perf/threads/judge.py <out>       # the rows, then the rule
  python3 perf/threads/judge.py --selftest

<out> holds run.py's readings.jsonl (rows 3 to 13), a folder a pin made by
perf/pins/turns.sh's form (perf09/, perf08/, perf08-load/, each run in
<form>-<round>.txt; rows 1 and 2), and hand.json: what a reader counted, as
{"floor": <share of a processor>, "14": {"for": null, "why": ""}, "15": ...}.
A row with fewer than five good runs of either version is "not read" and
counts for neither.
"""
import importlib.util
import json
import os
import sys

A, B, CONTROL = "group", "shared", "one"
ROUNDS = 5
MS = 1e6


def middle(xs):
    return sorted(xs)[len(xs) // 2]


def real(x, y, need, lower=True, least=0.0):
    """Which of x (group's) and y (shared's) is really better, or None, and
    the gap between their middles over the smaller. `need` is the least gap,
    `least` the least difference in the reading's own unit."""
    mx, my = middle(x), middle(y)
    gap = abs(mx - my) / min(mx, my) if min(mx, my) > 0 else float("inf") if mx != my else 0.0
    win = None
    if gap >= need and abs(mx - my) >= least:
        if max(x) < min(y):
            win = A if lower else B
        elif max(y) < min(x):
            win = B if lower else A
    return win, gap


other = {A: B, B: A}


class Runs:
    def __init__(self, recs, pins, hand):
        self.recs, self.pins, self.hand = recs, pins, hand

    def get(self, row, form, *path):
        """The reading at `path` in each good run of `row`, one a round."""
        by = {}
        for r in self.recs:
            if r["row"] != row or r["form"] != form or "void" in r or r.get("short"):
                continue
            v = r["read"]
            for p in path:
                v = v.get(p) if isinstance(v, dict) else None
            if v is not None:
                by[r["round"]] = v
        return [by[k] for k in sorted(by)]

    def both(self, row, *path):
        x, y = self.get(row, A, *path), self.get(row, B, *path)
        return (x, y) if len(x) >= ROUNDS and len(y) >= ROUNDS else None


def say(name, xs, scale, unit, shown=3):
    return f"{name} {middle(xs) / scale:.{shown}g} {unit} ({min(xs) / scale:.{shown}g} to {max(xs) / scale:.{shown}g})"


def pairtext(p, scale, unit, control=None):
    t = f"{say(A, p[0], scale, unit)}, {say(B, p[1], scale, unit)}"
    return t + (f", {say(CONTROL, control, scale, unit)}" if control else "")


def merge(wins):
    """One row's parts: better in any and not worse in another."""
    w = {x for x in wins if x}
    return w.pop() if len(w) == 1 else None


def judge(d):
    """Each row: (number, winner or None, heavy, text)."""
    out = []

    def add(n, win, heavy, text):
        out.append((n, win, bool(heavy and win), text))

    # 1
    p = d.pins.get("perf09")
    if p:
        win, gap = real(p[A], p[B], 0.05, lower=False)
        add(1, win, gap >= 0.10, pairtext((p[A], p[B]), 1e3, "thousand a second", p.get(CONTROL)))
    else:
        add(1, None, False, "not read")
    # 2
    ps = [d.pins.get("perf08"), d.pins.get("perf08-load")]
    if all(ps):
        got = [real(p[A], p[B], 0.20) for p in ps]
        win = merge([g[0] for g in got])
        add(2, win, any(g[0] == win and g[1] >= 0.25 for g in got),
            "; ".join(pairtext((p[A], p[B]), 1e3, "ms p99", p.get(CONTROL)) for p in ps))
    else:
        add(2, None, False, "not read")
    # 3
    c, m = d.both("quiet3", "idle", "cpu"), d.both("quiet3", "idle", "rss")
    if c and m:
        win = merge([real(*c, 0.20, least=0.005)[0], real(*m, 0.20, least=5e6)[0]])
        add(3, win, False, f"{pairtext(c, 0.01, '% of a processor', d.get('quiet3', CONTROL, 'idle', 'cpu'))}; "
                           f"{pairtext(m, 1e6, 'MB')}")
    else:
        add(3, None, False, "not read")
    # 4: a version fails when most of its runs do. A run that never came
    # up is written void twice over, so its failures are counted apart.
    def fails(form):
        bad = why = 0
        for k in range(1, ROUNDS + 1):
            rs = [r for r in d.recs if r["row"] == "quiet2000" and r["form"] == form and r["round"] == k
                  and not r.get("short")]
            good = [r for r in rs if "void" not in r]
            if not rs:
                return None, "not read"
            if not good:
                bad, why = bad + 1, rs[-1]["void"]
                continue
            big, few = good[-1]["read"]["2000"], good[-1]["read"]["8"]
            if big["ready_s"] > 120:
                bad, why = bad + 1, f"ready in {big['ready_s']:.0f} s"
            elif big["light"]["all"]["p99"] > 2 * few["light"]["all"]["p99"]:
                bad, why = bad + 1, "the light write's p99 over twice its own at 8 groups"
        return bad * 2 > ROUNDS, f"{bad} of {ROUNDS} runs failed" + (f" ({why})" if bad else "")
    fa, fb = fails(A), fails(B)
    ready = d.both("quiet2000", "2000", "ready_s")
    p99 = d.both("quiet2000", "2000", "light", "all", "p99")
    text = f"{A}: {fa[1]}; {B}: {fb[1]}"
    if ready and p99:
        text += f"; ready: {pairtext(ready, 1, 's')}; light p99: {pairtext(p99, MS, 'ms')}"
    win = None if None in (fa[0], fb[0]) or fa[0] == fb[0] else B if fa[0] else A
    add(4, win, True, text)
    # 5
    c = d.both("quiet2000", "2000", "idle", "cpu")
    if c:
        win, _ = real(*c, 0.20, least=0.01)
        text = pairtext(c, 0.01, "% of a processor", d.get("quiet2000", CONTROL, "2000", "idle", "cpu"))
        floor = d.hand.get("floor")
        if floor is None:
            win, text = None, text + "; the floor is not read, so not judged"
        else:
            text += f"; the floor, parked threads alone, {floor * 100:.2g} %"
            if win == B and floor <= 0.01:
                win, text = None, text + ": goes away with quiet groups"
        add(5, win, False, text)
    else:
        add(5, None, False, "not read")
    # 6
    def each(form):
        return [(x - y) / 996 for x, y in zip(d.get("quiet2000", form, "2000", "idle", "rss"),
                                              d.get("quiet2000", form, "8", "idle", "rss"))]
    x, y = each(A), each(B)
    if len(x) >= ROUNDS and len(y) >= ROUNDS:
        add(6, real(x, y, 0.20, least=2048)[0], False, pairtext((x, y), 1024, "KB a resource", each(CONTROL)))
    else:
        add(6, None, False, "not read")
    # 7
    lat, spd = d.both("among", "paced", "all", "p99"), d.both("among", "flat", "all", "answered")
    if lat and spd:
        win = merge([real(*lat, 0.20)[0], real(*spd, 0.05, lower=False)[0]])
        add(7, win, False, f"{pairtext(lat, MS, 'ms p99')}; {pairtext(spd, 1e4, 'thousand a second')}")
    else:
        add(7, None, False, "not read")
    # 8 and 9
    ks = ("4", "16")
    tot = [d.both("many", k, "flat", "all", "answered") for k in ks]
    if all(tot):
        add(8, merge([real(*t, 0.05, lower=False)[0] for t in tot]), False,
            "; ".join(f"{k} busy: {pairtext(t, 8e3, 'thousand a second', d.get('many', CONTROL, k, 'flat', 'all', 'answered'))}"
                      for k, t in zip(ks, tot)))
    else:
        add(8, None, False, "not read")
    wor = [d.both("many", k, "half", "worst_p99") for k in ks]
    if all(wor):
        add(9, merge([real(*t, 0.20)[0] for t in wor]), False,
            "; ".join(f"{k} busy: {pairtext(t, MS, 'ms p99')}" for k, t in zip(ks, wor)))
    else:
        add(9, None, False, "not read")
    # 10
    two = d.both("pair", "meet", "all", "answered")
    solo = {f: d.get("pair", f, "alone", "all", "answered") for f in (A, B)}
    if two and all(solo.values()):
        win, _ = real(*two, 0.05, lower=False)
        lost = {A: two[0], B: two[1]}.get(other.get(win), [1])
        heavy = win and middle(lost) < 0.9 * middle(solo[other[win]])
        odds = d.hand.get("odds")
        add(10, win, heavy, pairtext(two, 8e3, "thousand a second")
            + f"; one alone: {pairtext((solo[A], solo[B]), 8e3, 'thousand a second')}"
            + (f"; a random pair meets on both threads {odds['both']:.0%}, on one {odds['one']:.0%}" if odds else ""))
    else:
        add(10, None, False, "not read")
    # 11
    parts, heavy, text = [], False, []
    for k, most in (("half", 10), ("flat", 100), ("picture", 10), ("restore", 10)):
        t = d.both("beside", k, "p99")
        if not t:
            parts = None
            break
        win, _ = real(*t, 0.20)
        parts.append(win)
        text.append(f"{k}: {pairtext(t, MS, 'ms p99', d.get('beside', CONTROL, k, 'p99'))}")
        if win:
            mine, lost = (middle(t[0]), middle(t[1])) if win == A else (middle(t[1]), middle(t[0]))
            bad = {f: sum(c != "-" for c in d.get("beside", f, k, "codes")) * 2 > ROUNDS for f in (A, B)}
            if lost > most * MS >= mine or bad[other[win]] and not bad[win]:
                heavy = True
    if parts is None:
        add(11, None, False, "not read")
    else:
        add(11, merge(parts), heavy, "; ".join(text))
    # 12
    parts, text = [], []
    for ms in ("2000", "30000"):
        h, g = d.both("stuck", ms, "hit"), d.both("stuck", ms, "gap_ms", "worst")
        if not (h and g):
            parts = None
            break
        parts += [real(*h, 0.0, least=1)[0], real(*g, 0.20)[0]]
        text.append(f"{int(ms) // 1000} s: stopped {A} {middle(h[0])}, {B} {middle(h[1])} of 16; longest "
                    f"{pairtext(g, 1e3, 's')}")
    add(12, merge(parts) if parts else None, False, "; ".join(text) if parts else "not read")
    # 13
    g, b = d.both("restart", "gap_ms", "worst"), d.both("restart", "back_s")
    if g and b:
        add(13, merge([real(*g, 0.20)[0], real(*b, 0.20)[0]]), False,
            f"every resource answers after {pairtext(g, 1e3, 's')}; server 1 back after {pairtext(b, 1, 's')}")
    else:
        add(13, None, False, "not read")
    for n in (14, 15):
        x = d.hand.get(str(n))
        add(n, x["for"] if x else None, False, x["why"] if x else "not read")
    return out


def rule(rows):
    """What FRAME.md's "From rows to a recommendation" says."""
    heavy = [w for _, w, h, _ in rows if h]
    if heavy and len(set(heavy)) == 1:
        return heavy[0], f"every heavy row points to {heavy[0]} (rows {', '.join(str(n) for n, _, h, _ in rows if h)})"
    count = {f: sum(w == f for _, w, _, _ in rows) for f in (A, B)}
    head = "the heavy rows split" if heavy else "no row is heavy"
    lead = max(count, key=count.get)
    if count[lead] - count[other[lead]] >= 2:
        return lead, f"{head}; {lead} counts {count[lead]} rows and {other[lead]} {count[other[lead]]}"
    return None, f"{head}; {A} counts {count[A]} rows and {B} {count[B]}: no winner, so the plan in force, {A}, stays"


def load(out):
    recs = []
    path = os.path.join(out, "readings.jsonl")
    if os.path.exists(path):
        with open(path) as f:
            recs = [json.loads(x) for x in f if x.strip()]
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location("turns", os.path.join(here, "..", "pins", "turns.py"))
    turns = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(turns)
    import re
    pins = {}
    for pin in ("perf09", "perf08", "perf08-load"):
        got = {}
        for form in (A, B, CONTROL):
            for k in range(1, ROUNDS + 1):
                try:
                    with open(os.path.join(out, pin, f"{form}-{k}.txt"), errors="replace") as f:
                        text = f.read()
                except OSError:
                    continue
                m = re.search(turns.READ[pin][0], text, re.M)
                # A miss of the pin's own bar is a reading here all the same.
                why = [w for w in turns.voids(text) if w != "not a pass by its own reading"]
                if m and not why:
                    got.setdefault(form, []).append(float(m.group(1)))
        if len(got.get(A, [])) >= ROUNDS and len(got.get(B, [])) >= ROUNDS:
            pins[pin] = got
    hand = {}
    if os.path.exists(os.path.join(out, "hand.json")):
        with open(os.path.join(out, "hand.json")) as f:
            hand = json.load(f)
    if os.path.exists(os.path.join(out, "pairs.json")):
        with open(os.path.join(out, "pairs.json")) as f:
            hand.setdefault("odds", json.load(f).get("odds"))
    return Runs(recs, pins, hand)


def show(d):
    rows = judge(d)
    for n, win, heavy, text in rows:
        print(f"row {n}: {'counts for ' + win + (', heavy' if heavy else '') if win else 'counts for neither'}: {text}")
    win, why = rule(rows)
    print(f"rule: {win or 'no winner'}: {why}")
    return rows, win


# The self-test: made-up readings, each with one thing changed.


def made(change=None):
    """Both versions reading the same, the control beside; `change(form,
    round, row, read)` alters a reading in place."""
    recs = []
    five = [0.98, 1.0, 1.01, 0.99, 1.02]
    for form in (CONTROL, A, B):
        for k in range(1, ROUNDS + 1):
            j = five[k - 1]
            c = lambda p99, n=80_000: {"answered": n * j, "p99": p99 * MS * j, "codes": "-"}
            idle = lambda cpu, mb: {"cpu": cpu * j, "rss": mb * 1e6 * j}
            rows = {
                "quiet3": {"idle": idle(0.03, 10)},
                "quiet2000": {"8": {"idle": idle(0.03, 10), "light": {"all": c(1.0)}, "ready_s": 0.1},
                              "2000": {"idle": idle(0.2, 210), "light": {"all": c(1.2)}, "ready_s": 1.0}},
                "among": {"paced": {"all": c(1.2)}, "flat": {"all": c(40, 5_000_000)}},
                "many": {n: {"flat": {"all": c(40, 4_000_000)}, "half": {"worst_p99": 2 * MS * j}} for n in ("4", "16")},
                "pair": {"alone": {"all": c(40, 4_000_000)}, "meet": {"all": c(40, 4_000_000)}},
                "beside": {n: c(2.0) for n in ("alone", "half", "flat", "picture", "restore")},
                "stuck": {n: {"hit": 4, "gap_ms": {"worst": 1000 * j}} for n in ("50", "2000", "30000")},
                "restart": {"gap_ms": {"worst": 1000 * j}, "back_s": 0.5 * j},
            }
            for row, read in rows.items():
                rec = {"row": row, "form": form, "round": k, "short": False, "read": read}
                if change:
                    change(form, k, row, read, rec)
                recs.append(rec)
    pins = {p: {f: [v * j for j in five] for f in (A, B, CONTROL)} for p, v in
            (("perf09", 300_000), ("perf08", 1500), ("perf08-load", 3000))}
    hand = {"floor": 0.05, "14": {"for": None, "why": "-"}, "15": {"for": None, "why": "-"}}
    return Runs(recs, pins, hand)


def selftest():
    bad = []

    def want(name, d, row, win, heavy, verdict="any"):
        rows = judge(d)
        got = next(r for r in rows if r[0] == row)
        v = rule(rows)[0]
        if (got[1], got[2]) != (win, heavy) or verdict != "any" and v != verdict:
            bad.append(f"{name}: row {row} gave {got[1]}, heavy {got[2]}, the rule {v}; wanted {win}, {heavy}, {verdict}")

    d = made()
    if any(w for _, w, _, _ in judge(d)) or rule(judge(d))[0] is not None:
        bad.append("two versions alike gave a winner")
    # Speed: 6 % counts one, 12 % is heavy, 4 % and an overlap nothing.
    for f, win, heavy in ((1.06, B, False), (1.12, B, True), (1.04, None, False), (0.88, A, True)):
        d = made()
        d.pins["perf09"][B] = [v * f for v in d.pins["perf09"][B]]
        want(f"speed {f}", d, 1, win, heavy, win if heavy else None)
    d = made()
    d.pins["perf09"][B] = [v * 1.2 for v in d.pins["perf09"][B][:4]] + [299_000]
    want("one slow run of five", d, 1, None, False, None)
    d = made()
    d.pins["perf08"][B] = [v * 1.3 for v in d.pins["perf08"][B]]
    want("delay", d, 2, A, True, A)
    d = made()
    d.pins["perf08"][B] = [v * 1.3 for v in d.pins["perf08"][B]]
    d.pins["perf08-load"][A] = [v * 1.3 for v in d.pins["perf08-load"][A]]
    want("delay, one each way", d, 2, None, False, None)

    def on(form, row, *path, by=None, to=None):
        def change(f, k, r, read, rec):
            if f == form and r == row:
                v = read
                for p in path[:-1]:
                    v = v[p]
                v[path[-1]] = to if by is None else v[path[-1]] * by
        return change

    want("idle, small", made(on(A, "quiet3", "idle", "cpu", by=1.5)), 3, B, False, None)
    want("idle, too small to matter", made(on(A, "quiet3", "idle", "cpu", by=1.1)), 3, None, False)
    want("2,000 groups, slow", made(on(A, "quiet2000", "2000", "ready_s", to=130)), 4, B, True, B)
    want("2,000 groups, p99", made(on(B, "quiet2000", "2000", "light", "all", "p99", by=2)), 4, A, True, A)

    def dead(f, k, r, read, rec):
        if f == A and r == "quiet2000":
            rec["void"] = "server 0 ended"
    want("2,000 groups, dead", made(dead), 4, B, True, B)
    want("quiet cost", made(on(A, "quiet2000", "2000", "idle", "cpu", by=2)), 5, B, False)
    d = made(on(A, "quiet2000", "2000", "idle", "cpu", by=2))
    d.hand["floor"] = 0.004
    want("quiet cost that goes away", d, 5, None, False)
    want("memory", made(on(A, "quiet2000", "2000", "idle", "rss", by=1.5)), 6, B, False)
    want("among", made(on(A, "among", "paced", "all", "p99", by=1.4)), 7, B, False)
    want("many", made(on(B, "many", "16", "flat", "all", "answered", by=1.2)), 8, B, False)
    want("the worst", made(on(B, "many", "4", "half", "worst_p99", by=1.5)), 9, A, False)
    want("a pair", made(on(B, "pair", "meet", "all", "answered", by=0.93)), 10, A, False, None)
    want("a pair, heavy", made(on(B, "pair", "meet", "all", "answered", by=0.8)), 10, A, True, A)
    want("beside, small", made(on(B, "beside", "half", "p99", by=3)), 11, A, False, None)
    want("beside, heavy", made(on(B, "beside", "restore", "p99", by=30)), 11, A, True, A)
    want("beside, flat out under 100 ms", made(on(B, "beside", "flat", "p99", by=30)), 11, A, False)
    want("stuck", made(on(B, "stuck", "2000", "hit", to=8)), 12, A, False)
    want("restart", made(on(A, "restart", "back_s", by=2)), 13, B, False)

    # Heavy rows that split fall back to the count.
    def split(f, k, r, read, rec):
        on(B, "beside", "restore", "p99", by=30)(f, k, r, read, rec)
        on(A, "quiet2000", "2000", "ready_s", to=130)(f, k, r, read, rec)
        on(A, "quiet2000", "2000", "idle", "rss", by=1.5)(f, k, r, read, rec)
        on(A, "quiet3", "idle", "cpu", by=1.5)(f, k, r, read, rec)
    want("a split, then the count", made(split), 11, A, True, B)

    def short(f, k, r, read, rec):
        rec["short"] = k == 5 and f == B
    d = made(short)
    if any("not read" not in t for n, _, _, t in judge(d) if n in (3, 7, 8, 9, 10, 11, 12, 13)):
        bad.append("four runs were judged")
    for b in bad:
        print("FAIL " + b)
    print("ok threads judge" if not bad else f"FAILED threads judge: {len(bad)}")
    return bool(bad)


if __name__ == "__main__":
    if sys.argv[1:] == ["--selftest"]:
        sys.exit(selftest())
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    show(load(sys.argv[1]))
