#!/usr/bin/env python3
"""Plant each mistake of mutants.txt in a copy of Derive.tla and run TLC.

A mistake is caught when a safety property fails on a bound, or DONE does
(TLC's deadlock check), tried on the bounds in order, or when a reach goal
can no longer be reached.

Environment: TLA_JAR (the tla2tools jar), WORK (a scratch folder, default
./target/work), LIMIT (seconds a run may take, default 3600), WORKERS
(default 2), JAVA_MEM (the JVM's memory flags, default -Xmx3g), BOUNDS (the
safety bounds, in order, default every exhaustive one, smallest first).
Usage: mutate.py [id ...]   writes results/mutants.json and, with no id, results/mutants.md
"""
import json, os, shutil, signal, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.path.abspath(os.environ.get("WORK", "./target/work"))
JAR = os.environ.get("TLA_JAR", "tla2tools.jar")
LIMIT = int(os.environ.get("LIMIT", "3600"))
MEM = os.environ.get("JAVA_MEM", "-Xmx3g").split()
# Every exhaustive bound but the largest (d-twice-gap), the quickest first.
SAFETY = os.environ.get("BOUNDS", "d-short d-apart d-two d-full d-drop d-cut d-lag d-lazy d-refuse d-tail d-tail-lazy "
                        "d-gap d-twice d-twice-lazy d-three d-gap-tail d-twice-tail").split()
REACH = ["reach-jump", "reach-stop", "reach-fail", "reach-drop", "reach-both", "reach-goal"]


def mutants():
    rows = []
    for line in open(os.path.join(HERE, "mutants.txt")):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        mid, rule, old, new, note = [x.strip() for x in line.split(" ; ", 4)]
        rows.append(dict(id=mid, rule=rule, old=old, new=new, note=note))
    return rows


def plant(m):
    """The model with the mistake: `old` replaced once, on the one line marked with its rule."""
    lines = open(os.path.join(HERE, "Derive.tla")).read().split("\n")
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
                            "-config", cfg + ".cfg", "Derive.tla"]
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
        if "Deadlock reached" in line:
            return dict(verdict="violated", what="DONE fails (a deadlock)", secs=secs)
    return dict(verdict="error", what="TIMEOUT" if "TIMEOUT" in out else "TLC error", secs=secs)


def main():
    want = sys.argv[1:]
    rows = []
    for m in mutants():
        if want and m["id"] not in want:
            continue
        folder = os.path.join(WORK, "mutant-" + m["id"])
        shutil.rmtree(folder, ignore_errors=True)
        os.makedirs(folder)
        open(os.path.join(folder, "Derive.tla"), "w").write(plant(m))
        for cfg in SAFETY + REACH:
            shutil.copy(os.path.join(HERE, cfg + ".cfg"), folder)
        row = dict(id=m["id"], rule=m["rule"], note=m["note"], caught=False, by="", runs=[])
        for cfg in SAFETY:
            r = tlc(folder, cfg)
            row["runs"].append(dict(bound=cfg, **r))
            if r["verdict"] == "violated":
                row.update(caught=True, by=f"{r['what']} ({cfg})")
                break
            if r["verdict"] == "error":
                row.update(by=f"{r['what']} on {cfg}")
                break
        for cfg in ([] if row["caught"] or row["by"] else REACH):
            r = tlc(folder, cfg)
            row["runs"].append(dict(bound=cfg, **r))
            if r["verdict"] == "pass":
                row.update(caught=True, by=f"the goal of {cfg} can no longer be reached")
                break
        shutil.rmtree(folder, ignore_errors=True)
        rows.append(row)
        print(m["id"], m["rule"], "CAUGHT" if row["caught"] else "not caught", row["by"], flush=True)
    out = os.path.join(HERE, "results")
    os.makedirs(out, exist_ok=True)
    path = os.path.join(out, "mutants.json")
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

    with open(os.path.join(out, "mutants.md"), "w") as f:
        f.write("# Planted mistakes\n\nMade by `mutate.py` from `mutants.txt`. A mistake is caught when a "
                "safety property or DONE fails on a bound, or when a reach goal can no longer be reached.\n")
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
