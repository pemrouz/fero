#!/usr/bin/env python3
"""Plant each mistake of mutants.txt in a copy of OneLink.tla and run TLC.

A mistake is caught when a safety property or NoStuck fails on a bound
(small, deep, mid, then main; each lies inside main's world), or when a
reach goal can no longer be reached.

With --lapse: each mistake of lapse-mutants.txt in a copy of Lapse.tla, on
lapse-small-group, then the reach checks with Fence "group", then
lapse-main-group (README, "Before lapse-main and the planted mistakes"); a
probe skips lapse-main-group. Results go to results/lapse-mutants.*.

Environment: TLA_JAR (the tla2tools jar), WORK (a scratch folder, default
./target/work), LIMIT (seconds a run may take, default 3600), WORKERS
(default 2), JAVA_MEM (the JVM's memory flags, default -Xmx3g), BOUNDS (the
safety bounds, in order, default "small deep mid main").
Usage: mutate.py [--lapse] [id ...]   writes results/mutants.json and, with no id, results/mutants.md
"""
import json, os, shutil, signal, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.path.abspath(os.environ.get("WORK", "./target/work"))
JAR = os.environ.get("TLA_JAR", "tla2tools.jar")
LIMIT = int(os.environ.get("LIMIT", "3600"))
MEM = os.environ.get("JAVA_MEM", "-Xmx3g").split()
LAPSE = "--lapse" in sys.argv[1:]
if LAPSE:
    SPEC, LIST, OUT = "Lapse", "lapse-mutants.txt", "lapse-mutants"
    REACH = ["lapse-reach-lapselost", "lapse-reach-newlife", "lapse-reach-fedunknown",
             "lapse-reach-replay", "lapse-reach-renewunknown", "lapse-reach-refused"]
    # The cheap runs first: a mistake one of them catches never needs lapse-main.
    ORDER = [("lapse-small-group", "safety")] + [(c, "reach") for c in REACH] + [("lapse-main-group", "safety")]
    PROBE_SKIP = {"lapse-main-group"}
else:
    SPEC, LIST, OUT = "OneLink", "mutants.txt", "mutants"
    SAFETY = os.environ.get("BOUNDS", "small deep mid main").split()
    REACH = ["reach-both", "reach-relayed", "reach-writecheck", "reach-onefails", "reach-writeknown"]
    ORDER = [(c, "safety") for c in SAFETY] + [(c, "reach") for c in REACH]
    PROBE_SKIP = set()


def mutants():
    rows = []
    for line in open(os.path.join(HERE, LIST)):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        mid, rule, old, new, note = [x.strip() for x in line.split(" ; ", 4)]
        rows.append(dict(id=mid, rule=rule, old=old, new=new, note=note))
    return rows


def plant(m):
    """The model with the mistake: `old` replaced once, on the one line marked with its rule."""
    lines = open(os.path.join(HERE, SPEC + ".tla")).read().split("\n")
    marked = [i for i, x in enumerate(lines) if x.endswith("@rule " + m["rule"])]
    if len(marked) != 1:
        sys.exit(f"{m['id']}: {len(marked)} lines marked {m['rule']}")
    i = marked[0]
    if lines[i].count(m["old"]) != 1:
        sys.exit(f"{m['id']}: the old text is not once on the line marked {m['rule']}")
    lines[i] = lines[i].replace(m["old"], m["new"])
    return "\n".join(lines)


def tlc(folder, cfg):
    meta = os.path.join(folder, "meta-" + cfg)
    shutil.rmtree(meta, ignore_errors=True)
    cmd = ["java"] + MEM + ["-XX:+UseParallelGC", "-cp", JAR, "tlc2.TLC", "-noGenerateSpecTE",
                            "-workers", os.environ.get("WORKERS", "2"), "-metadir", meta,
                            "-config", cfg + ".cfg", SPEC + ".tla"]
    t0 = time.time()
    p = subprocess.Popen(cmd, cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         text=True, start_new_session=True)
    try:
        out, _ = p.communicate(timeout=LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        out, _ = p.communicate()
        out += "\nTIMEOUT\n"
    shutil.rmtree(meta, ignore_errors=True)
    secs = int(time.time() - t0)
    if "No error has been found" in out:
        return dict(verdict="pass", what="", secs=secs)
    for line in out.split("\n"):
        if "is violated" in line:
            return dict(verdict="violated", what=line.replace("Error: ", "").strip(), secs=secs)
    return dict(verdict="error", what="TIMEOUT" if "TIMEOUT" in out else "TLC error", secs=secs)


def main():
    want = [a for a in sys.argv[1:] if a != "--lapse"]
    rows = []
    for m in mutants():
        if want and m["id"] not in want:
            continue
        folder = os.path.join(WORK, "mutant-" + m["id"])
        shutil.rmtree(folder, ignore_errors=True)
        os.makedirs(folder)
        open(os.path.join(folder, SPEC + ".tla"), "w").write(plant(m))
        for cfg, _ in ORDER:
            text = open(os.path.join(HERE, cfg + ".cfg")).read()
            if LAPSE:
                text = text.replace('Fence = "none"', 'Fence = "group"')
            open(os.path.join(folder, cfg + ".cfg"), "w").write(text)
        row = dict(id=m["id"], rule=m["rule"], note=m["note"], caught=False, by="", runs=[])
        for cfg, kind in ORDER:
            if m["id"][0] == "x" and cfg in PROBE_SKIP:
                continue
            r = tlc(folder, cfg)
            row["runs"].append(dict(bound=cfg, **r))
            if kind == "safety" and r["verdict"] == "violated":
                row.update(caught=True, by=f"{r['what']} ({cfg})")
                break
            if kind == "reach" and r["verdict"] == "pass":
                row.update(caught=True, by=f"the goal of {cfg} can no longer be reached")
                break
            if kind == "safety" and r["verdict"] == "error":
                row.update(by=f"{r['what']} on {cfg}")
                break
        shutil.rmtree(folder, ignore_errors=True)
        rows.append(row)
        print(m["id"], m["rule"], "CAUGHT" if row["caught"] else "not caught", row["by"], flush=True)
    out = os.path.join(HERE, "results")
    os.makedirs(out, exist_ok=True)
    path = os.path.join(out, OUT + ".json")
    if want and os.path.exists(path):
        old = {r["id"]: r for r in json.load(open(path))}
        old.update({r["id"]: r for r in rows})
        rows = [old[k] for k in sorted(old)]
    json.dump(rows, open(path, "w"), indent=1)
    if want:
        print("results/mutants.md is left as it is: a run of every mistake writes it")
        return
    report(rows, out)


def report(rows, out):
    real = [r for r in rows if r["id"][0] == "m"]
    probes = [r for r in rows if r["id"][0] == "x"]
    n = sum(r["caught"] for r in real)
    head = "| id | rule | the mistake | caught by | runs |\n|---|---|---|---|---|\n"

    def line(r, miss):
        secs = sum(x["secs"] for x in r["runs"])
        return f"| {r['id']} | `{r['rule']}` | {r['note']} | {r['by'] or miss} | {len(r['runs'])}, {secs} s |\n"

    with open(os.path.join(out, OUT + ".md"), "w") as f:
        f.write(f"# Planted mistakes\n\nMade by `mutate.py` from `{LIST}`. A mistake is caught when a "
                "safety property" + ("" if LAPSE else " or `NoStuck`") +
                " fails on a bound, or when a reach goal can no longer be reached.\n")
        f.write(f"\n**{n} of {len(real)} caught" + (f" ({100 * n // len(real)} %)" if real else "") + ".**\n\n")
        f.write(head + "".join(line(r, "**not caught**") for r in real))
        if probes:
            k = sum(not r["caught"] for r in probes)
            f.write(f"\n## Probes: {k} of {len(probes)} not caught, as expected\n\n"
                    "Changes the design says are harmless in this world. They should NOT be caught.\n\n")
            f.write(head + "".join(line(r, "not caught") for r in probes))
    print(f"all: {n} of {len(real)} caught; probes: {sum(not r['caught'] for r in probes)} of {len(probes)} not caught")


if __name__ == "__main__":
    main()
