#!/usr/bin/env python3
"""Write every .cfg of the call-stream model, and runs.list, the list run.sh reads.

The page (README.md) fixes the candidates, the worlds and the runs.  Two
tables below hold them; everything else is made from them, so a world's
constants are the same for every candidate.

Usage: python3 configs.py      (run it in this folder; it rewrites every
                                generated .cfg and runs.list)

runs.list has one line per run:  <stage> <candidate> <module> <cfg> <want>
  stage  1 (safety), 2 (order, resend, live, reach), big, rsw (every world
         with resend, for the pick's step 2 only)
  want   pass (safety: a violation is a result for the candidate),
         record (order runs, O1Await and OtherOnce: either answer is a
                 result),
         violated (reach), live (the "always can finish" check),
         unreached (a reach check whose premise the frame rules out: it must
                    pass)
"""
import os

HERE = os.path.dirname(os.path.abspath(__file__))

# The candidates: name -> (Kernel, Client, Frame).  Frame "run" keeps the
# table of running calls and the reading of skipped on, as the record ran.
CANDIDATES = {
    "ka-c0": ("Ka", "C0", "run"),
    "ka-c1": ("Ka", "C1", "run"),
    "kag-c0": ("Kag", "C0", "run"),
    "kah-c0": ("Kah", "C0", "run"),
    "kbg-c0": ("Kbg", "C0", "run"),
    "kbh-c0": ("Kbh", "C0", "run"),
    "kbg-c1": ("Kbg", "C1", "run"),
    "kbh-c1": ("Kbh", "C1", "run"),
    # The owed run (V5-44 item 3; README, "The owed run"): kag-c0 again, in two frames.
    "kag-c0b": ("Kag", "C0", "built"),   # judged: the table and the reading of skipped off
    "kag-c0r": ("Kag", "C0", "run"),     # the record frame: both on
}
OWED = {"kag-c0b", "kag-c0r"}
# As built since a method on a row acts alone (V5-69; README, "Calls that act
# alone"): kag-c0b, but each call's writes land with its end, and a call is not
# refused behind another.  It runs on the worlds whose calls write their own
# partition alone.
ACTS = "kags-c0b"
CANDIDATES[ACTS] = ("Kags", "C0", "built")
OWED.add(ACTS)

# The first 13 worlds: Script, C, MaxCrash, MaxDup, MaxLoss, Retry, Door, Timeout.
WORLDS = {
    "core":       ("CP",        1, 0, 0, 0, False, False, False),
    "crash":      ("CP",        1, 2, 0, 0, False, False, False),
    "dup":        ("CP",        2, 1, 1, 0, False, False, False),
    "loss":       ("PCP",       1, 1, 0, 1, False, True,  False),
    # Here so that r-revive ("a run made stale by a Revive") can be reached.
    # crash cannot reach it: in CP nothing can enter the log before the call is taken, and under
    # rechain the call is taken once, so every run is in term 0 and the first
    # leader change already made it stale.  Here, loss's constants with a second
    # leader change: PCP's first write can enter the log before the call, so
    # a crash can drop it and the call is then taken in term 1, and a Revive
    # makes that run stale.
    "revive":     ("PCP",       1, 2, 0, 1, False, True,  False),
    "retry":      ("CP",        1, 1, 0, 1, True,  False, False),
    "part":       ("CPPq",      1, 1, 0, 1, False, False, True),
    "pipe":       ("CC",        1, 1, 0, 0, False, False, False),
    "nest":       ("Nest",      1, 1, 0, 0, False, False, False),
    "nest-pipe":  ("NestPipe",  1, 1, 0, 0, False, False, False),
    "nest-cross": ("NestCross", 1, 1, 0, 0, False, False, False),
    "chain":      ("Chain",     1, 1, 0, 0, False, False, False),
    "other":      ("CO",        1, 1, 0, 0, False, False, False),
}

# The owed run's new worlds (README, "The owed run", section 3), small
# first: a world for each miss the record marked dead or bound.  They run
# for the two owed names only, with every safety property, the five and
# O1Def, as the worlds above do.
NEW_WORLDS = {
    "wnest":       ("WNest",      1, 0, 0, 0, False, False, False),
    "wnx":         ("WNestCross", 1, 0, 0, 0, False, False, False),
    "wnest-crash": ("WNest",      1, 1, 0, 0, False, False, False),
    "loss-dup":    ("PCP",        1, 1, 1, 1, False, True,  False),
    "revive-dup":  ("PCP",        1, 2, 1, 1, False, True,  False),
    "loss-c2":     ("PCP",        2, 1, 0, 1, False, True,  False),
    "retry-c2":    ("CP",         2, 1, 0, 1, True,  False, False),
    "wnx-crash":   ("WNestCross", 1, 1, 0, 0, False, False, False),
}

# The worlds of calls that act alone: calls behind calls, and a write behind both.
ALONE_WORLDS = {
    "ccp":         ("CCP",       1, 1, 0, 0, False, False, False),
    "ccp-loss":    ("CCP",       1, 1, 0, 1, False, True,  False),
    "ccc":         ("CCC",       1, 1, 0, 0, False, False, False),
    "ccc-crash":   ("CCC",       1, 2, 0, 0, False, False, False),
}
ALONE_ONLY = {"CP", "PCP", "CPPq", "CC", "CCP", "CCC", "CPC"}

# The other runs' constants.
RESEND = {
    "rs-crash": ("CP", 2, 1, 0, 1, False, False, False),
    "rs-loss":  WORLDS["loss"],
    "rs-other": ("CO", 2, 1, 0, 1, False, False, False),
}
LIVE = {
    "live":       ("CP", 1, 1, 0, 1, False, False, False),
    "nest-live":  WORLDS["nest"],
    "chain-live": WORLDS["chain"],
    # The world retry, not cut.  A live run is cut only over 300,000 states.
    # With a retry read as a new ask, made when its call is told
    # unknown and numbered at its first send, the uncut graph has at most
    # 91,709 states (ka-c0; ka-c1 67,791; kag-c0 18,458; kah-c0 18,659;
    # kbg-c0 23,718; kbh-c0 23,738; kbg-c1 and kbh-c1 17,419).  An earlier
    # model read a retry as the same ask; its graph had 314,600 states for
    # ka-c0, so it was cut (MaxLoss 1 -> 0) then.
    "retry-live": WORLDS["retry"],
    "turns-live": ALONE_WORLDS["ccp"],
}
BIG = {
    "big-crash": ("CP",  2, 2, 0, 0, False, False, False),
    "big-dup":   ("CP",  2, 2, 1, 0, False, False, False),
    "big-cpc":   ("CPC", 1, 1, 0, 0, False, False, False),
}

# The reach checks: name -> (the predicate, the world or run, who it applies to).
ALL = set(CANDIDATES)
C1 = {c for c in CANDIDATES if c.endswith("-c1")}
KB = {c for c in CANDIDATES if c.startswith("kb")}
REACH = [
    ("r-ok",         "NotOk",        "crash",      ALL),
    ("r-o1",         "NotO1",        "core",       ALL),
    ("r-o1-fault",   "NotO1Fault",   "crash",      ALL),
    ("r-unknown",    "NotUnknown",   "loss",       ALL),
    # r-revive cannot be reached on crash (see the world revive above), so it
    # runs on revive.
    ("r-revive",     "NotRevive",    "revive",     ALL),
    ("r-back",       "NotBack",      "crash",      ALL),
    ("r-stale",      "NotStale",     "crash",      ALL),
    ("r-dup",        "NotDup",       "dup",        ALL),
    ("r-second",     "NotSecond",    "rs-crash",   ALL),
    ("r-wait",       "NotWait",      "rs-crash",   ALL),
    ("r-skip",       "NotSkip",      "rs-crash",   ALL),
    ("r-nest",       "NotNest",      "nest",       ALL),
    ("r-nest-pipe",  "NotNestPipe",  "nest-pipe",  ALL),
    ("r-nest-cross", "NotNestCross", "nest-cross", ALL),
    ("r-chain",      "NotChain",     "chain",      ALL),
    ("r-other",      "NotOther",     "other",      ALL),
    ("r-retry",      "NotRetry",     "retry",      ALL),
    ("r-wait-c1",    "NotWaitC1",    "core",       C1),
    ("r-timeout",    "NotTimeout",   "part",       C1),
    # r-gap and r-hold on core leave out the C1 forms, kbg-c1 and kbh-c1:
    # there they cannot be reached.  The write behind the call waits in the
    # client until the call is answered, and on core that answer is ok,
    # which comes only once the end record has committed, so the write is
    # never refused gap or held.  x-gap-c1 and x-hold-c1 below stand in for
    # them, on part.
    ("r-gap",        "NotGap",       "core",       {c for c in KB - C1 if c.startswith("kbg")}),
    ("r-busy",       "NotBusy",      "core",       {"kag-c0"} | OWED),
    ("r-hold",       "NotHold",      "core",       {"kah-c0"} | {c for c in KB - C1 if c.startswith("kbh")}),
    # A trace test of the call copy rule Drop the words.: a
    # call's copy sent again before any take still reaches an ok.
    ("t-again",      "NotAgain",     "dup",        ALL),
    # Run only if the need probe s11 is caught Drop the words.; listed so it can be.
    ("r-cancel",     "NotCancel",    "loss",       KB),
    # A recorded extra: r-revive's
    # premise on crash's constants with resend.  There the resent call is
    # taken in term 1, and a Revive makes that run stale.
    ("x-revive",     "NotRevive",    "crash-resend", ALL),
    # These stand in for r-gap and r-hold
    # on core for the C1 forms (see above).  An ask passes the client wait
    # only to another partition, which the world part has (the write to q).
    ("x-gap-c1",     "NotGap",       "part",       {c for c in KB & C1 if c.startswith("kbg")}),
    ("x-hold-c1",    "NotHold",      "part",       {c for c in KB & C1 if c.startswith("kbh")}),
    # The owed run (README, "The owed run", section 2): the premises of
    # DoorTrue and DoorRests, on loss, one of the worlds with the door.
    ("r-door",       "NotDoor",      "loss",       OWED),
    ("r-door-back",  "NotDoorBack",  "loss",       OWED),
    ("r-door-tail",  "NotDoorTail",  "loss",       OWED),
    # Calls that act alone: a call taken while an earlier one of its writer to its partition runs.
    ("r-turns",      "NotTurns",     "pipe",       {ACTS}),
]

# As built, a call's skipped reads as ok, so no call is told skipped: the
# premise must not be reached (README, The owed run, section 1).
UNREACHED = {("kag-c0b", "r-skip")}

# O1Await (recorded, not required; added after the run): the order across an
# awaited call, on the four nested worlds, where O1Def, read by writer,
# judges few pairs or none.  It runs for the seven candidates that keep
# O1Def on every world (all but ka-c0, stage 2).  Its reach check, x-await,
# runs on the nested worlds where a handler makes a change after an await:
# on nest-cross none does, so O1Await judges nothing there.
KEEP_O1DEF = ALL - {"ka-c0"}
AWAIT_WORLDS = ["nest", "nest-pipe", "nest-cross", "chain"]
AWAIT_REACH = ["nest", "nest-pipe", "chain"]

# Places of the reach checks that are neither a world nor a resend run.
REACH_ONLY = {"crash-resend": (WORLDS["crash"], "resend")}

SAFETY = ["Once", "InOrder", "SlotSeq", "OneRun", "OkTrue", "NoFalseSkip", "NoStuck"]
# The properties the owed run adds (README, "The owed run", section 2): in
# every safety run of the two owed names.
FIVE = ["DoorTrue", "NoFalseSkipOwn", "OkOwnNumber", "NoLostOk", "DoorRests"]

def tla(v):
    if isinstance(v, bool):
        return "TRUE" if v else "FALSE"
    if isinstance(v, int):
        return str(v)
    return '"%s"' % v

def cfg_text(cand, consts, after, spec, invariants, what):
    kernel, client, frame = CANDIDATES[cand]
    script, c, crash, dup, loss, retry, door, timeout = consts
    lines = ["\\* %s.  Made by configs.py; do not edit by hand." % what,
             "SPECIFICATION %s" % spec, "CONSTANTS"]
    for k, v in [("Kernel", kernel), ("Client", client), ("Frame", frame), ("AfterUnknown", after),
                 ("Script", script), ("C", c), ("MaxCrash", crash), ("MaxDup", dup),
                 ("MaxLoss", loss), ("Retry", retry), ("Door", door), ("Timeout", timeout)]:
        lines.append("  %s = %s" % (k, tla(v)))
    if invariants:
        lines.append("INVARIANTS " + " ".join(invariants))
    lines.append("CHECK_DEADLOCK FALSE")
    return "\n".join(lines) + "\n"

def safety(consts, cand):
    retry = consts[5]
    return ([("OneRunPerNumber" if (p == "OneRun" and retry) else p) for p in SAFETY]
            + (FIVE if cand in OWED else []))

def main():
    for f in os.listdir(HERE):
        if f.endswith(".cfg"):
            os.remove(os.path.join(HERE, f))
    runs = []
    def emit(stage, cand, module, name, want, consts, after, spec, invariants, what):
        if cand == ACTS and (consts[0] not in ALONE_ONLY or after == "resend"):
            return
        if consts == ALONE_WORLDS["ccp"] and cand != ACTS:
            return
        path = os.path.join(HERE, name + ".cfg")
        with open(path, "w") as f:
            f.write(cfg_text(cand, consts, after, spec, invariants, what))
        runs.append((stage, cand, module, name, want))

    for cand in CANDIDATES:
        # The owed names run the new worlds too, in stage 1 and in O1Def.
        worlds = dict(WORLDS, **NEW_WORLDS) if cand in OWED else WORLDS
        if cand == ACTS:
            worlds = dict(worlds, **ALONE_WORLDS)
        # Stage 1: the safety runs, every world, rechain.
        for w, consts in worlds.items():
            emit("1", cand, "CallStream", "%s-%s" % (cand, w), "pass", consts, "rechain", "Spec",
                 safety(consts, cand), "%s, world %s: the safety properties" % (cand, w))
        # Stage 2: the order runs.
        for w, consts in worlds.items():
            emit("2", cand, "CallStream", "%s-o1def-%s" % (cand, w), "record", consts, "rechain",
                 "Spec", ["O1Def"], "%s, world %s: O1Def (required)" % (cand, w))
        for w, consts in (worlds if cand == ACTS else WORLDS).items():
            if consts[2] > 0 or consts[4] > 0:
                emit("2", cand, "CallStream", "%s-o1all-%s" % (cand, w), "record", consts,
                     "rechain", "Spec", ["O1All"], "%s, world %s: O1All (recorded)" % (cand, w))
        if cand in KEEP_O1DEF:
            for w in AWAIT_WORLDS:
                emit("2", cand, "CallStream", "%s-o1await-%s" % (cand, w), "record", WORLDS[w],
                     "rechain", "Spec", ["O1Await"], "%s, world %s: O1Await (recorded)" % (cand, w))
        # Stage 2: the resend runs.
        for r, consts in RESEND.items():
            emit("2", cand, "CallStream", "%s-%s" % (cand, r), "pass", consts, "resend", "Spec",
                 safety(consts, cand), "%s, %s: the safety properties, with resend" % (cand, r))
        emit("2", cand, "CallStream", "%s-rs-other-once" % cand, "record", RESEND["rs-other"],
             "resend", "Spec", ["OtherOnce"], "%s, rs-other: OtherOnce (recorded)" % cand)
        # Stage 2: the live runs.
        for r, consts in LIVE.items():
            emit("2", cand, "CallStreamLive", "%s-%s" % (cand, r), "live", consts, "rechain",
                 "LSpec", [], "%s, %s: the always-can-finish check" % (cand, r))
        # Stage 2: the reach checks.
        for name, pred, where, who in REACH:
            if cand not in who:
                continue
            if where in WORLDS:
                consts, after = WORLDS[where], "rechain"
            elif where in NEW_WORLDS:
                consts, after = NEW_WORLDS[where], "rechain"
            elif where in RESEND:
                consts, after = RESEND[where], "resend"
            else:
                consts, after = REACH_ONLY[where]
            if (cand, name) in UNREACHED:
                want, must = "unreached", "must not be reached"
            else:
                want, must = "violated", "must be reached"
            emit("2", cand, "CallStreamReach", "%s-%s" % (cand, name), want, consts, after,
                 "RSpec", [pred], "%s, %s on %s: the premise %s" % (cand, name, where, must))
        if cand in KEEP_O1DEF:
            for w in AWAIT_REACH:
                emit("2", cand, "CallStreamReach", "%s-x-await-%s" % (cand, w), "violated", WORLDS[w],
                     "rechain", "RSpec", ["NotAwait"],
                     "%s, x-await on %s: the premise must be reached" % (cand, w))
        # As built, no ask may be told skipped on a judged world: NotSkipped
        # must pass on each (README, "The owed run", section 1).  It reads
        # only status, so it runs under NSpec, where the event variable seen
        # stays empty: the safety run's states.  Under RSpec, seen splits
        # each state, and an "unreached" check walks them all (wnx-crash:
        # about 8 times the safety run's states).
        if cand == "kag-c0b":
            for w, consts in worlds.items():
                emit("2", cand, "CallStreamReach", "%s-n-skipped-%s" % (cand, w), "unreached",
                     consts, "rechain", "NSpec", ["NotSkipped"],
                     "%s, n-skipped on %s: the premise must not be reached" % (cand, w))
        # Big bounds, optional.
        for b, consts in BIG.items():
            emit("big", cand, "CallStream", "%s-%s" % (cand, b), "pass", consts, "rechain", "Spec",
                 safety(consts, cand), "%s, %s: the safety properties (optional big bound)" % (cand, b))
        # Every world with resend, for the pick's step 2.
        for w, consts in WORLDS.items():
            emit("rsw", cand, "CallStream", "%s-rsw-%s" % (cand, w), "pass", consts, "resend",
                 "Spec", safety(consts, cand), "%s, world %s with resend: the safety properties" % (cand, w))

    with open(os.path.join(HERE, "runs.list"), "w") as f:
        f.write("# Made by configs.py: stage candidate module cfg want\n")
        for r in runs:
            f.write(" ".join(r) + "\n")
    print("wrote %d cfgs" % len(runs))

if __name__ == "__main__":
    main()
