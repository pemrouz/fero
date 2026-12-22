#!/usr/bin/env python3
"""The rows of FRAME.md read on `many` and `drive` (rows 3 to 13).

  python3 perf/threads/run.py <out> [--forms one,group,shared] [--rounds 1-5]
      [--rows quiet3,quiet2000,among,many,pair,beside,stuck,restart]
      [--short] [--rates <file>] [--dir <folder>] [--cores <n>]
  python3 perf/threads/run.py <out> --calibrate

Each reading is one JSON line appended to <out>/readings.jsonl: the row, the
form, the round, what was read, and what the servers said when they stopped.
Odd rounds run the forms in the order given, even rounds backwards. A run
whose servers do not say the form asked, whose client was 90 % busy or more,
or whose servers lost tape bytes is written with
`"void": "<why>"`, and made again once.

--calibrate reads the control alone, flat out, and writes <out>/rates.json,
half of each total, which the paced rows then use. --short is a check of the
runner, never a reading. --cores is the count for `shared`, else its own.
"""
import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

import hold

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(HERE, "target", "release")
CPUS = sorted(os.sched_getaffinity(0))
TICK = os.sysconf("SC_CLK_TCK")
FLAT = 16384  # PERF-09's writes in flight, over all its sessions.
PORT = [47520]


class Void(Exception):
    """A run that may not count."""


def taskset(cpus):
    return ["taskset", "-c", ",".join(map(str, cpus))]


class Server:
    """One `many`, its lines read as they come."""

    def __init__(self, k, hosts, folder, form, cpus, cores, lead, many):
        env = dict(os.environ, FERO_BARE_THREADS=form)
        env.pop("FERO_BARE_CORES", None)
        if form == "shared" and cores:
            env["FERO_BARE_CORES"] = str(cores)
        env.pop("MANY_LEAD", None)
        if lead:
            env["MANY_LEAD"] = "1"
        self.hosts = hosts
        self.k, self.form, self.dir = k, form, os.path.join(folder, f"s{k}")
        os.makedirs(self.dir, exist_ok=True)
        self.err = open(os.path.join(folder, f"err{k}"), "a")
        args = taskset(cpus) + [many, self.dir, ",".join(hosts), str(k)]
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err, env=env,
                                  text=True, bufsize=1)
        self.lines, self.cond = [], threading.Condition()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            with self.cond:
                self.lines.append(line.rstrip("\n"))
                self.cond.notify_all()
        with self.cond:
            self.lines.append("")
            self.cond.notify_all()

    def wait(self, start, secs=60, after=0):
        """The first line from `after` on that starts with `start`."""
        end = time.monotonic() + secs
        with self.cond:
            while True:
                for line in self.lines[after:]:
                    if line.startswith(start):
                        return line
                left = end - time.monotonic()
                if left <= 0 or self.p.poll() is not None and self.lines[-1:] == [""]:
                    raise Void(f"server {self.k} said no `{start}` in {secs} s (ended {self.p.poll()})")
                self.cond.wait(min(left, 0.5))

    def tell(self, line, answer, secs=120):
        at = len(self.lines)
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()
        return self.wait(answer, secs, at)

    def snap(self):
        """Its processor time in ns, memory in bytes, threads, and each
        thread's time by its number."""
        pid = self.p.pid
        with open(f"/proc/{pid}/stat") as f:
            v = f.read().rsplit(")", 1)[1].split()
        cpu = (int(v[11]) + int(v[12])) * 1_000_000_000 // TICK
        with open(f"/proc/{pid}/status") as f:
            rss = int(re.search(r"VmRSS:\s+(\d+)", f.read()).group(1)) * 1024
        tasks = {}
        for t in os.listdir(f"/proc/{pid}/task"):
            try:
                with open(f"/proc/{pid}/task/{t}/comm") as f:
                    name = f.read().strip()
                with open(f"/proc/{pid}/task/{t}/schedstat") as f:
                    ran, waited, slices = map(int, f.read().split())
                tasks[int(t)] = (name, ran, waited, slices)
            except FileNotFoundError:
                pass
        return {"at": time.monotonic_ns(), "cpu": cpu, "rss": rss, "threads": len(tasks), "tasks": tasks}

    def kernel_threads(self):
        return {t: v for t, v in self.snap()["tasks"].items() if v[0].startswith("fero-kernel")}

    def files(self):
        n = 0
        for _, _, names in os.walk(self.dir):
            n += len(names)
        return n

    def ran(self):
        """The settings its lives' node files name (SHELL 2.15 item 4), and
        how many files; a build from before the setting names none."""
        said, n = set(), 0
        for at, _, names in os.walk(self.dir):
            for name in names:
                if name.startswith("node-"):
                    n += 1
                    with open(os.path.join(at, name), errors="replace") as f:
                        said.update(re.findall(r"\bthreads=([a-z]+)", f.read()) or ["unnamed"])
        return said, n

    def stop(self):
        if self.p.poll() is None:
            self.p.stdin.close()
        try:
            self.p.wait(60)
        except subprocess.TimeoutExpired:
            self.p.kill()
            raise Void(f"server {self.k} did not stop in 60 s")
        line = next((x for x in self.lines if x.startswith("stopped ")), None)
        if line is None:
            with open(self.err.name) as f:
                raise Void(f"server {self.k} ended {self.p.returncode} with no `stopped`: {f.read()[-400:]}")
        m = re.match(r"stopped (\w+) blocks (\d+) pauses (\S+) tape-lost (\d+) turns (\d+) turn-max (\d+)", line)
        return {"released": m[1], "blocks": int(m[2]), "pauses": m[3], "tape_lost": int(m[4]), "turns": int(m[5]),
                "turn_max": int(m[6])}

    def kill(self):
        self.p.send_signal(signal.SIGKILL)
        self.p.wait()


def used(a, b):
    """Between two snaps: processor time as a share of one processor, and
    each kernel thread's, and the slices a second."""
    ns = b["at"] - a["at"]
    kinds = {}
    for t, (name, ran, _, slices) in b["tasks"].items():
        ran0, slices0 = (a["tasks"][t][1], a["tasks"][t][3]) if t in a["tasks"] else (0, 0)
        kind = "kernel" if name.startswith("fero-kernel") else name
        c = kinds.setdefault(kind, [0, 0, 0])
        c[0] += ran - ran0
        c[1] += slices - slices0
        c[2] += 1
    return {"cpu": (b["cpu"] - a["cpu"]) / ns, "rss": b["rss"], "threads": b["threads"],
            "by": {k: {"cpu": v[0] / ns, "runs_s": round(v[1] * 1e9 / ns), "n": v[2]} for k, v in kinds.items()}}


class World:
    """The servers of one run, in a folder of their own."""

    def __init__(self, a, form, n, lead=True):
        self.a, self.form, self.n = a, form, n
        # The test dial that hands every lead to server 1 stops a group's
        # writes for seconds when server 1 is dead or still, so the rows that
        # kill it or hold it leave the leads where the elections put them.
        self.hand = lead and n > 1
        self.folder = tempfile.mkdtemp(prefix="threads-", dir=a.dir)
        PORT[0] = 47520 if PORT[0] > 47900 else PORT[0] + 3
        self.hosts = [f"127.0.0.1:{PORT[0] + k}" for k in range(n)]
        # Three: every processor for all of it. Alone: the last is the
        # client's, the rest the server's.
        self.cpus, self.client = (CPUS, CPUS) if n > 1 else (CPUS[:-1], CPUS[-1:])
        self.s = []
        for k in range(n):
            self.start(k)
        # The clients name the leaders' server first.
        self.first = 1 if n > 1 else 0
        self.order = [self.hosts[self.first]] + [h for k, h in enumerate(self.hosts) if k != self.first]

    def start(self, k):
        s = Server(k, self.hosts, self.folder, self.form, self.cpus, self.a.cores, self.hand,
                   self.a.bins.get(self.form, os.path.join(BIN, "many")))
        s.wait("up")
        if k < len(self.s):
            self.s[k] = s
        else:
            self.s.append(s)
        return s

    @property
    def lead(self):
        return self.s[self.first]

    def open(self, prefix, n, start=0):
        """Opens on every server; the slowest's time in ns."""
        return max(int(s.tell(f"open {prefix} {start} {n}", f"opened {prefix} {start} ").split()[-1]) for s in self.s)

    def drive(self, flows, *more, wait=True):
        args = taskset(self.client) + [os.path.join(BIN, "drive"), "--hosts", ",".join(self.order)]
        for f in flows:
            args += ["--flow", f]
        p = subprocess.Popen(args + [str(m) for m in more], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        return Drive(p).done() if wait else Drive(p)

    def written(self, prefix, n):
        """Each of `n` resources written over two rows and answered: the
        time in s."""
        at = time.monotonic()
        self.drive([f"name={prefix},n={n},rate=1,rows=2,link=shared"], "--fill", "--warm", 0, "--secs", 0, "--drain", 0)
        return time.monotonic() - at

    def end(self):
        said = []
        try:
            for s in self.s:
                said.append(s.stop())
                ran, files = s.ran()
                if ran != {self.form} and not (self.form == "one" and ran == {"unnamed"}):
                    raise Void(f"server {s.k}'s node files name {sorted(ran)}, not {self.form}")
                said[-1]["node_files"] = files
        finally:
            for s in self.s:
                if s.p.poll() is None:
                    s.p.kill()
            shutil.rmtree(self.folder, ignore_errors=True)
        for k, w in enumerate(said):
            if w["tape_lost"]:
                raise Void(f"server {k}: tape bytes lost {w['tape_lost']}")
        return said


class Drive:
    """A client under way: its lines, read as they come."""

    def __init__(self, p):
        self.p, self.lines, self.at, self.cond = p, [], {}, threading.Condition()
        self.t = threading.Thread(target=self._read, daemon=True)
        self.t.start()

    def _read(self):
        for line in self.p.stdout:
            with self.cond:
                self.lines.append(line.strip())
                self.at.setdefault(line.strip(), time.monotonic())
                self.cond.notify_all()

    def until(self, line, secs=120):
        with self.cond:
            if not self.cond.wait_for(lambda: line in self.at or self.p.poll() is not None, secs) or line not in self.at:
                raise Void(f"the client said no `{line}`")

    def done(self, secs=240):
        try:
            self.p.wait(secs)
        except subprocess.TimeoutExpired:
            self.p.kill()
            raise Void(f"the client did not end in {secs} s")
        self.t.join(5)
        if self.p.returncode != 0:
            raise Void(f"the client ended {self.p.returncode}: {self.p.stderr.read()[-400:]}")
        r = {"flows": {}}
        for line in self.lines:
            w = line.split()
            if w[0] == "filled":
                r["filled"] = int(w[1])
            elif w[0] == "late":
                r["late"] = [int(w[1]), int(w[2])]
            elif w[0] == "cpu":
                r["client"] = int(w[1]) / max(int(w[3]), 1)
            elif w[0] in ("flow", "all"):
                name = w[1] if w[0] == "flow" else "all"
                w = w[2:] if w[0] == "flow" else w[1:]
                f = dict(zip(w[::2], w[1::2]))
                f = {k: (v if k == "codes" else int(v)) for k, v in f.items()}
                if name == "all":
                    r["all"] = f
                else:
                    r["flows"][name] = f
        if r.get("client", 0) >= 0.9:
            raise Void(f"the client's processor was {r['client']:.0%} busy")
        return r


def small(r):
    """A client's reading with its flows cut to their worst and their
    spread, when there are many."""
    fl = r.pop("flows")
    if len(fl) <= 4:
        r["flows"] = fl
    if fl:
        r["worst_p99"] = max(f["p99"] for f in fl.values())
        lo, hi = min(f["answered"] for f in fl.values()), max(f["answered"] for f in fl.values())
        r["slow_over_fast"] = lo / hi if hi else 0
    return r


# The rows. Each gives its reading.


def quiet3(a, form):
    """Row 3."""
    w = World(a, form, 3)
    opened = w.open("r", 4)
    w.written("r", 4)
    time.sleep(1 if a.short else 5)
    s0 = w.lead.snap()
    time.sleep(3 if a.short else 60)
    s1 = w.lead.snap()
    return w, {"opened_ns": opened, "idle": used(s0, s1), "files": w.lead.files()}


def quiet2000(a, form):
    """Rows 4, 5 and 6: 8 groups, then 100 and 500, then 2,000."""
    r = {}
    light = "name=r,n=1,rate=1000,rows=1000"
    # A run that ends at 2,000 still says what it read before.
    a.part = r
    for n in (4, 50, 250, 1000):
        w = World(a, form, 1)
        at = time.monotonic()
        opened = w.open("r", n)
        w.written("r", n)
        ready = time.monotonic() - at
        time.sleep(1 if a.short else 3)
        s0 = w.lead.snap()
        time.sleep(2 if a.short else 60 if n == 1000 else 15)
        s1 = w.lead.snap()
        one = {"opened_ns": opened, "ready_s": ready, "idle": used(s0, s1), "files": w.lead.files()}
        if n in (4, 1000):
            one["light"] = small(w.drive([light], "--fill", "--warm", 1, "--secs", 2 if a.short else 10))
        r[str(2 * n)] = one
        if n == 1000:
            return w, r
        w.end()
    raise AssertionError


def among(a, form):
    """Row 7."""
    w = World(a, form, 1)
    n = 250
    w.open("r", n)
    w.written("r", n)
    secs = 2 if a.short else 10
    paced = w.drive(["name=r,n=1,rate=1000,rows=1000"], "--fill", "--warm", 1, "--secs", secs)
    flat = w.drive([f"name=r,n=1,rate=0,rows=1000,window={FLAT}"], "--warm", 1, "--secs", secs)
    return w, {"paced": small(paced), "flat": small(flat)}


def many(a, form):
    """Rows 8 and 9."""
    r = {}
    secs = 2 if a.short else 8
    for n in (2, 4, 16, 64):
        w = World(a, form, 1)
        w.open("r", n)
        flat = w.drive([f"name=r,n={n},rate=0,rows=1000,window={FLAT // n}"], "--fill", "--warm", 1, "--secs", secs)
        r[str(n)] = {"flat": small(flat)}
        if n in (4, 16) and not a.calibrate:
            rate = max(a.rates[f"many{n}"] // n, 1)
            paced = w.drive([f"name=r,n={n},rate={rate},rows=1000,window={FLAT // n}"], "--warm", 1, "--secs", secs)
            r[str(n)]["half"] = small(paced)
        if n == 64:
            return w, r
        w.end()
    raise AssertionError


def pairs(w, n):
    """Opens `r0` to `r<n-1>` and picks, for `shared`, one that has both its
    groups on `r0`'s two threads and one that shares as few as any does, by
    the node records; and the share of all pairs that meet on both threads and
    on one. On three threads no two resources share none, so the second pair
    shares one. For another form the same names, so each opens as many."""
    w.open("r", n)
    on = placement(w.lead)
    if w.form != "shared":
        return None, on, {}
    mine = on["r0"]
    meet = next((k for k in range(1, n) if set(on[f"r{k}"]) == set(mine)), None)
    apart = min(range(1, n), key=lambda k: len(set(on[f"r{k}"]) & set(mine)))
    alls = [len(set(on[f"r{i}"]) & set(on[f"r{j}"])) for i in range(n) for j in range(i)]
    odds = {"both": alls.count(2) / len(alls), "one": alls.count(1) / len(alls),
            "apart_shares": len(set(on[f"r{apart}"]) & set(mine))}
    if meet is None:
        raise Void("no two resources share both threads")
    return (meet, apart), on, odds


def placement(server):
    """Each resource's threads, group 0's then group 1's, as the server's own
    lines say them: `placed <name> <thread of 0> <thread of 1>`."""
    on = {}
    for line in server.lines:
        m = re.match(r"placed (\S+) (\d+) (\d+)", line)
        if m:
            on[m[1]] = (int(m[2]), int(m[3]))
    return on


def pair(a, form):
    """Row 10. The two that meet under `shared` are the same two names under
    every form: a.meet, found once by --pairs."""
    secs = 2 if a.short else 8
    w = World(a, form, 1)
    w.open("r", a.open)
    one = w.drive([f"name=r,from=0,n=1,rate=0,rows=1000,window={FLAT}"], "--fill", "--warm", 1, "--secs", secs)
    r = {"alone": small(one)}
    for name, k in (("meet", a.meet), ("apart", a.apart)):
        if k is None:
            continue
        two = [f"name=r,from={j},n=1,rate=0,rows=1000,window={FLAT // 2}" for j in (0, k)]
        r[name] = small(w.drive(two, "--fill", "--warm", 1, "--secs", secs))
    return w, r


def beside(a, form):
    """Row 11: `r0` is the light one, `r<meet>` its neighbour."""
    secs = 3 if a.short else 10
    rows = 50_000 if a.short else 1_000_000
    w = World(a, form, 1)
    w.open("r", a.open)
    k = a.meet
    light = "name=r,from=0,n=1,rate=200,rows=100"
    got = lambda r: r["flows"]["r0"]
    r = {"alone": got(w.drive([light], "--fill", "--warm", 1, "--secs", secs))}
    near = f"name=r,from={k},n=1,rows=1000,window={FLAT}"
    r["half"] = got(w.drive([light, f"{near},rate={a.rates['one']}"], "--warm", 1, "--secs", secs))
    r["flat"] = got(w.drive([light, f"{near},rate=0"], "--warm", 1, "--secs", secs))
    w.end()
    # A server of its own, so the journal a restore reads holds the same
    # writes under every form.
    w = World(a, form, 1)
    w.open("r", a.open)
    w.drive([light], "--fill", "--warm", 0, "--secs", 0)
    w.drive([f"name=r,from={k},n=1,rate=1,rows={rows},window={FLAT}"], "--fill", "--warm", 0, "--secs", 0, "--drain", 0)
    # A picture, three times over the window.
    d = w.drive([light], "--warm", 1, "--secs", secs, wait=False)
    d.until("window start")
    took = []
    for _ in range(1 if a.short else 3):
        out = subprocess.run(taskset(w.client) + [os.path.join(BIN, "drive"), "picture", w.order[0], f"r{k}"],
                             capture_output=True, text=True, timeout=150).stdout.split()
        if out[:1] != ["pictured"]:
            raise Void(f"the picture did not come whole: {out}")
        took.append(int(out[2]))
    whole = d.done()
    r["picture"] = dict(got(whole), took=took, inside="window end" in d.at)
    # A close and an open with the rows to restore.
    d = w.drive([light], "--warm", 1, "--secs", secs, wait=False)
    d.until("window start")
    w.lead.tell(f"close r{k}", f"closed r{k}")
    at = time.monotonic()
    w.lead.tell(f"reopen r{k}", f"reopened r{k}")
    w.drive([f"name=r,from={k},n=1,rate=1,rows=2"], "--fill", "--warm", 0, "--secs", 0, "--drain", 0)
    back = time.monotonic() - at
    r["restore"] = dict(got(d.done()), back_s=back)
    return w, r


def stuck(a, form):
    """Row 12."""
    r = {}
    for ms in (50, 2000, 30_000):
        if a.short and ms == 30_000:
            ms = 4000
        w = World(a, form, 3, lead=False)
        n = 16
        w.open("r", n)
        w.written("r", n)
        secs = 4 + ms // 1000 + (6 if ms >= 1000 else 0)
        d = w.drive([f"name=r,n={n},rate=100,rows=100,window=4096"], "--fill", "--warm", 2, "--secs", secs,
                    "--patience", 1000, "--drain", 10, wait=False)
        d.until("window start")
        s0 = w.lead.kernel_threads()
        time.sleep(1)
        s1 = w.lead.kernel_threads()
        busiest = max(s1, key=lambda t: s1[t][1] - s0.get(t, (0, 0))[1])
        try:
            still = hold.hold(busiest, ms)
        except OSError as e:
            raise Void(f"the thread was not held: {e}")
        x = d.done()
        gaps = sorted((f["gap"] / 1e6 for f in x["flows"].values()), reverse=True)
        hit = [g for g in gaps if g > 200]
        said = w.end()
        r[str(ms)] = {"held_ms": still, "thread": s1[busiest][0], "hit": len(hit), "of": n,
                      "gap_ms": {"worst": gaps[0], "middle": gaps[len(gaps) // 2], "best": gaps[-1]},
                      "all": x["all"], "turn_max_ms": said[w.first]["turn_max"] / 1e6}
    return None, r


def restart(a, form):
    """Row 13: server 1 killed with 250 resources, started again. The time
    it is back counts from its start's own end (`up`), since a start after a
    kill first waits out the dead one's lock, the same for every form. It is
    back once it has answered a write to both groups of every resource, sent
    to it alone: the line's health does not reach every kernel thread yet."""
    n = 50 if a.short else 250
    w = World(a, form, 3, lead=False)
    w.open("r", n)
    w.written("r", n)
    d = w.drive([f"name=r,n={n},rate=4,rows=8,window=64,link=shared"], "--fill", "--warm", 1, "--secs",
                15 if a.short else 25, "--patience", 1000, wait=False)
    d.until("window start")
    time.sleep(1)
    w.lead.kill()
    time.sleep(1)
    at = time.monotonic()
    s = w.start(w.first)
    up = time.monotonic()
    s.tell(f"open r 0 {n}", "opened r 0 ")
    probe = subprocess.run(taskset(w.client) + [os.path.join(BIN, "drive"), "--hosts", s.hosts[s.k], "--flow",
                           f"name=r,n={n},rate=1,rows=2,link=shared", "--fill", "--warm", "0", "--secs", "0", "--drain", "0"],
                           capture_output=True, text=True, timeout=120)
    if probe.returncode != 0:
        raise Void(f"the restarted server's own client ended: {probe.stderr[-200:]}")
    back = time.monotonic() - up
    x = d.done()
    gaps = sorted(f["gap"] / 1e6 for f in x["flows"].values())
    return w, {"gap_ms": {"worst": gaps[-1], "middle": gaps[len(gaps) // 2]}, "up_s": up - at,
               "back_s": back, "all": x["all"]}


def kept(a, form):
    """Check 3, never timed: writes to 16 resources while each server in turn
    is killed and started again; then a clean stop, and `kept` reads the three
    dirs: every answered write there once, every copy the same, every tape
    replays."""
    n = 16
    w = World(a, form, 3, lead=False)
    w.open("r", n)
    w.written("r", n)
    path = os.path.join(w.folder, "answered")
    d = w.drive([f"name=r,n={n},rate=100,rows=50,window=256"], "--warm", 0, "--secs", 42, "--drain", 20,
                "--patience", 1000, "--answered", path, wait=False)
    d.until("window start")
    for k in (1, 0, 2):
        time.sleep(1)
        w.s[k].kill()
        time.sleep(0.5)
        w.start(k).tell(f"open r 0 {n}", "opened r 0 ")
    x = d.done()["all"]
    # The followers take the last commits.
    time.sleep(2)
    blocks = [s.stop()["blocks"] for s in w.s]
    for s in w.s:
        if s.ran()[0] - {"unnamed"} != {form}:
            raise Void(f"server {s.k} ran {s.ran()[0]}")
    out = subprocess.run([os.path.join(HERE, "kept", "target", "release", "threads-kept"), ",".join(w.hosts), path]
                         + [s.dir for s in w.s], capture_output=True, text=True)
    for s in w.s:
        s.p.poll()
    shutil.rmtree(w.folder, ignore_errors=True)
    print(out.stdout + out.stderr[-2000:], flush=True)
    print(f"kept {form}: answered {x['answered']}, again {x['again']}, moved {x['moved']}, left {x['left']}, "
          f"codes {x['codes']}, blocks {blocks}", flush=True)
    return out.returncode == 0


def find_pairs(a):
    """The two names that meet under `shared` and two that do not."""
    w = World(a, "shared", 1)
    got, on, odds = pairs(w, a.open)
    w.end()
    return {"meet": got[0], "apart": got[1], "odds": odds, "threads": sorted({t for v in on.values() for t in v})}


ROWS = {"quiet3": quiet3, "quiet2000": quiet2000, "among": among, "many": many, "pair": pair, "beside": beside,
        "stuck": stuck, "restart": restart}


def once(a, name, form, rnd):
    at = time.monotonic()
    w = None
    rec = {"row": name, "form": form, "round": rnd, "short": a.short}
    a.part = None
    try:
        w, got = ROWS[name](a, form)
        rec["read"] = got
        if w:
            rec["said"] = w.end()
    except (Void, subprocess.TimeoutExpired) as e:
        rec["void"] = str(e)
        rec["part"] = a.part
    finally:
        subprocess.run(["pkill", "-KILL", "-P", str(os.getpid())], check=False)
        for f in os.listdir(a.dir):
            if f.startswith("threads-"):
                shutil.rmtree(os.path.join(a.dir, f), ignore_errors=True)
    rec["took_s"] = round(time.monotonic() - at, 1)
    with open(os.path.join(a.out, "readings.jsonl"), "a") as f:
        f.write(json.dumps(rec) + "\n")
    print(f"{name} {form} {rnd}: {'void, ' + rec['void'] if 'void' in rec else 'read'} ({rec['took_s']} s)", flush=True)
    return "void" not in rec


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out")
    p.add_argument("--forms", default="one,group,shared")
    p.add_argument("--rounds", default="1-5")
    p.add_argument("--rows", default=",".join(ROWS))
    p.add_argument("--short", action="store_true")
    p.add_argument("--calibrate", action="store_true")
    p.add_argument("--pairs", action="store_true")
    p.add_argument("--kept", action="store_true")
    p.add_argument("--many", action="append", default=[], help="<form>=<a `many` of another tree>, when the "
                   "versions are not one binary; the client is this tree's for all")
    p.add_argument("--open", type=int, default=24)
    p.add_argument("--cores", type=int, default=0)
    p.add_argument("--dir", default=tempfile.gettempdir())
    a = p.parse_args()
    a.bins = dict(m.split("=", 1) for m in a.many)
    a.dir = tempfile.mkdtemp(prefix="run-", dir=a.dir)
    os.makedirs(a.out, exist_ok=True)
    rates, meet = os.path.join(a.out, "rates.json"), os.path.join(a.out, "pairs.json")
    if a.calibrate:
        a.rates = {}
        w = World(a, "one", 1)
        w.open("r", 1)
        secs = 2 if a.short else 8
        flat = f"name=r,n=1,rate=0,rows=1000,window={FLAT}"
        got = [w.drive([flat], "--fill", "--warm", 1, "--secs", secs)["all"]["answered"] / secs for _ in range(3)]
        w.end()
        half = {"one": int(sorted(got)[1] / 2)}
        w, r = many(a, "one")
        w.end()
        for n in (4, 16):
            half[f"many{n}"] = int(r[str(n)]["flat"]["all"]["answered"] / secs / 2)
        with open(rates, "w") as f:
            json.dump(half, f)
        print(f"half of the control's flat out, writes a second: {half}")
        return
    if a.pairs:
        got = find_pairs(a)
        with open(meet, "w") as f:
            json.dump(got, f)
        print(f"pairs: {got}")
        return
    if a.kept:
        good = [kept(a, form) for form in a.forms.split(",")]
        print("ok kept" if all(good) else "FAIL kept", flush=True)
        sys.exit(0 if all(good) else 1)
    rows, forms = a.rows.split(","), a.forms.split(",")
    lo, _, hi = a.rounds.partition("-")
    with open(rates) as f:
        a.rates = json.load(f)
    a.meet, a.apart = 1, 2
    if os.path.exists(meet):
        with open(meet) as f:
            m = json.load(f)
        a.meet, a.apart = m["meet"], m["apart"]
    elif "shared" in forms and {"pair", "beside"} & set(rows):
        sys.exit("run --pairs first: `pair` and `beside` need two names that share threads")
    for rnd in range(int(lo), int(hi or lo) + 1):
        for name in rows:
            for form in forms if rnd % 2 else reversed(forms):
                once(a, name, form, rnd) or once(a, name, form, rnd)
    shutil.rmtree(a.dir, ignore_errors=True)


if __name__ == "__main__":
    main()
