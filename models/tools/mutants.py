#!/usr/bin/env python3
"""mutants.py: score a TLA+ model's one-rule mutants, as decision V5-62 asks.

REQUIREMENTS DEV-03 asks a model to catch at least 85 % of its one-rule
mutants. V5-62 fixes how they are counted for slice 2's models, by DEV-10
(c) and (d):

 1. Ablation finds the rules. Each guard conjunct is dropped alone (it
    becomes TRUE) and each state update is dropped alone (the variable keeps
    its old value). A site is a rule only if a property then fails.
 2. The mutants of those rules are made here, from the text: drop each
    guard, flip each comparison (< and <=, > and >=), drop each update,
    swap each pair of updates whose order has a meaning.
 3. A mutant is set aside as equivalent only when its state graph (the
    states, the first states and the steps) equals the model's on every
    bound. The graphs come from TLC's `-dump dot`.
 4. A line tagged `\\* later: <slice>` holds a rule this slice's frame never
    reaches: its mutants are listed apart and counted at that slice. The
    tag is checked: the site's drop must be equivalent on every bound.
 5. The score: caught / (made - equivalent - frame-dead), against 85 %.
    A mutant TLC cannot evaluate, one that passes the state cap, and one
    that runs past the time limit stay in the denominator, not caught.

Commands:
  mutants.py sites  Model.tla                      the sites the marks give (no TLC)
  mutants.py ablate Model.tla --cfg a.cfg [...]    the ablation: which sites are rules
  mutants.py run    Model.tla --cfg a.cfg [...]    ablation, mutants, checks and the score
  mutants.py --selftest                            the toy in selftest/ against expected.json
Options: --out DIR (mutants.json and mutants.md; default target/<name>/out
here), --work DIR (TLC's scratch; default target/<name>/work here), --limit S
(seconds one TLC run may take, default 3600), --workers N (TLC workers,
default 1, so the search order and the cap's cut are fixed), --cap F (a run
that passes F times the model's distinct states on that bound with nothing
broken is unbounded; default 10), --resume (keep the results already in
--out's mutants.json; refused, with each change named, if any input
changed: a .tla file in the model's folder, a cfg or their order, --limit,
--cap, --workers, JAVA_MEM, the TLC jar's bytes, or this tool's text),
--name NAME (for the last line; default the module's name).
Environment: TLA_JAR (the tla2tools jar, required), JAVA_MEM (the JVM's
memory flags, default -Xmx2g), HEAVY (an optional command to run TLC
under).

The marks (README.md says the same, with an example):
  \\* MUTATE-BEGIN ... \\* MUTATE-END
      Only lines between these two comment lines are read. A model may
      have several such regions. Keep Init, the properties and the world's
      own steps outside them, or tag those lines env.
  /\\ guard
      Each `/\\` bullet that holds no primed variable, no UNCHANGED and no
      call of an action is one guard conjunct. Its drop makes it TRUE.
      Put one conjunct on each bullet line: `a /\\ b` on one line is one site.
      A bullet whose item is itself a list of bullets (`/\\ /\\ a`) is not
      a site; the inner bullets are.
  /\\ v' = e   (or v' \\in e)
      An update of v. Its drop makes it v' = v.
  Upd(old, new)
      A finer update inside a value, for example one field of an EXCEPT:
      `pc' = [pc EXCEPT ![p] = Upd(@, "cs")]`. The model defines
      `Upd(old, new) == new` outside the regions. Its drop keeps old. A
      `v' = e` bullet that holds Upd marks is not a site itself.
  \\* env
      At the end of a line: the sites that start on that line, and the
      comparisons on it, are the world's own steps or bounds. Never mutated.
  \\* later: <slice>
      At the end of a line: the sites that start on it, and the comparisons
      on it, are frame-dead. Their mutants are listed, not run, and counted
      at <slice>. Each such site is still dropped and run, and the tag is
      accepted only if that drop is equivalent on every bound (the frame
      never reaches it); else the last line is FAIL and names the line.
  A tag goes on the line where its site starts. A tag on a line that goes
  on with a site begun on an earlier line stops the tool with an error.
  Not sites: `v' = v` (it changes nothing), UNCHANGED, and a call of an
  action (`/\\ Go(1)`); the sites inside the action it calls are its own.
Notes: the tool lists, as a note, each thing in a region that no site
covers, so nothing is left out unseen: a comparison (not flipped), a
primed variable (no update is made of it there; `v' = v` excepted), an IF
whose condition holds no site, a CASE, a LET whose definitions hold no
site, and a call of an action defined outside the regions.
Comparisons are flipped only inside a site's text. Swaps are made only
inside an update, where an order exists: the entries a step appends to a
sequence (`s \\o <<a, b>>`) and the parts of one EXCEPT
(`[f EXCEPT ![i] = a, ![j] = b]`, where the later part wins when i = j).
A swap belongs to the update's whole list: when its parts are Upd marks,
it is made when any of them is a rule. The order of an action's
`v' = ...` bullets has no meaning in TLA+ (they happen at once), so
swapping them is no mutant.

How one mutant runs: on each bound, in the order the --cfg flags give,
with a state cap of --cap times the model's distinct states on that bound.
The first bound whose run breaks a property catches it, and the rest are
not run. Every report TLC gives of a broken property counts as caught: an
invariant, an action property, a temporal property, a property broken by
a first state, an Assert, an ASSUME or a POSTCONDITION that is false, and
a deadlock (when the cfg checks for it), whether TLC names the property
or gives its place (as it does for each part of a PROPERTY that is a
conjunction). A temporal property or a POSTCONDITION broken in a run that
reached the cap is not trusted (the cap cut the graph), so that run is
unbounded. If TLC's exit code says a property broke and no line says so
in a form read here, the tool stops: it must learn the form.

The classes, one for each mutant:
  caught      a property failed on some bound; the bound and property are kept
  ill-formed  TLC could not evaluate it (an error that is no property,
              with TLC's exit code for that: 75 to 77, or 255)
  unbounded   it passed the state cap with nothing broken
  timeout     a run passed --limit
  tlc-failed  Java or TLC stopped for its own reason: the JVM did not
              start, memory or stack ran out, a signal, another exit code
  survived    it held on every bound and its graph is not the model's
  equivalent  it held on every bound and its graph is the model's on each
  frame-dead  its line is tagged later; not run
When no bound catches it, the class is the first of ill-formed, unbounded,
timeout, tlc-failed that some bound gave. Only a mutant that held on every
bound gets the graph check. When its distinct state count differs from
the model's, it survived and no graph is needed. A mutant that does not
parse stops the tool: the marks were read wrong. A site whose drop ends
tlc-failed or timeout is unfinished, not "not a rule": while one is left,
the last line is FAIL and names it, to be run again with more time or
memory.

It ends with one line:
  ok mutants <name>: rules R, made M, equivalent E, frame-dead F, caught C of N (P %), bar 85 %; flips and swaps c of n (p %)
or the same line starting FAIL, when P is under 85 or a problem (an
unfinished ablation, a refused later tag) is named after it. A rule's own
drop is caught by construction, so the line gives the flips and swaps
apart; the bar is read on the whole.
"""
import argparse
import bisect
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.abspath(__file__)   # its text is part of a run's inputs
BAR = 85
WRAP = 'MutantsMC'          # the wrapper module TLC is run on

# ---------------------------------------------------------------------------
# Reading the model's text
# ---------------------------------------------------------------------------

def mask(text):
    """The text with comments blanked and each string's inside turned to
    underscores (newlines and offsets kept), so the scans below never read
    inside them. Also each line comment `\\* ...`
    with its line index, for the tags."""
    out = list(text)
    notes = {}
    i, n, depth, line = 0, len(text), 0, 0
    while i < n:
        ch = text[i]
        if ch == '\n':
            line += 1
            i += 1
            continue
        if depth:
            if text.startswith('(*', i):
                depth += 1
                out[i] = out[i + 1] = ' '
                i += 2
            elif text.startswith('*)', i):
                depth -= 1
                out[i] = out[i + 1] = ' '
                i += 2
            else:
                out[i] = ' '
                i += 1
            continue
        if text.startswith('(*', i):
            depth = 1
            out[i] = out[i + 1] = ' '
            i += 2
        elif text.startswith('\\*', i):
            j = text.find('\n', i)
            j = n if j < 0 else j
            notes[line] = text[i:j]
            for k in range(i, j):
                out[k] = ' '
            i = j
        elif ch == '"':
            j = i + 1
            while j < n and text[j] != '"' and text[j] != '\n':
                j += 2 if text[j] == '\\' else 1
            for k in range(i + 1, min(j, n)):
                out[k] = '_'            # the quotes stay, so trimming keeps a string
            i = j + 1
        else:
            i += 1
    return ''.join(out), notes


OPEN = ('(', '[', '{', '<<')
BRACKETS = re.compile(r'<<|>>|[()\[\]{}]')
CUT = re.compile(r'<<|>>|[()\[\]{}]|\b(?:IF|THEN|ELSE|LET|IN)\b')
# Every operator a comparison could be mistaken for comes first.
OPS = re.compile(r'<=>|-\+->|\|->|==|/=|<<|>>|<=|>=|=<|=>|->|<-|~>|<>|:>|<:|\\leq\b|\\geq\b|<|>')
FLIP = {'<': '<=', '<=': '<', '=<': '<', '\\leq': '<', '>': '>=', '>=': '>', '\\geq': '>'}
LEAD_SYM = ('==', ':', '(', '\\/', '/\\')
LEAD_WORD = re.compile(r'(?:^|\W)(IF|THEN|ELSE|IN)$')
DEF_ANY = re.compile(r'^(\s*(?:LET\s+)?)([A-Za-z_]\w*)\s*(?:\([^)]*\))?\s*==(?!=)')
UPDATE = re.compile(r"([A-Za-z_]\w*)\s*'\s*(?:=|\\in\b)")
SIMPLE = re.compile(r'^(?:@|[A-Za-z_]\w*|\d+|"[^"]*")$')
PLACE = re.compile(r'^line (\d+), col \d+ to line \d+, col \d+ of module (\w+)$')
ENV_TAG = re.compile(r'^\\\*\s*env\b')
LATER_TAG = re.compile(r'^\\\*\s*later:\s*(.*\S)')


def close_of(masked, i):
    """The index of the bracket that closes the one opened at i."""
    depth = 0
    for m in BRACKETS.finditer(masked, i):
        if m.group(0) in OPEN:
            depth += 1
        else:
            depth -= 1
            if depth == 0:
                return m.start()
    raise ValueError(f'no closing bracket for the one at offset {i}')


def top_split(masked, a, b):
    """Split masked[a:b] at its top-level commas: [(start, end)], trimmed.
    Stops at the first bracket that closes one opened before a."""
    out, depth, start = [], 0, a
    for m in re.finditer(r'<<|>>|[()\[\]{},]', masked[:b]):
        if m.start() < a:
            continue
        t = m.group(0)
        if t == ',':
            if depth == 0:
                out.append((start, m.start()))
                start = m.end()
        elif t in OPEN:
            depth += 1
        else:
            depth -= 1
            if depth < 0:
                b = m.start()
                break
    out.append((start, b))
    return [trim(masked, x, y) for x, y in out]


def trim(masked, a, b):
    while a < b and masked[a].isspace():
        a += 1
    while b > a and masked[b - 1].isspace():
        b -= 1
    return a, b


def cut_item(masked, a, b):
    """A bullet's item ends at the first bracket it did not open, or at a
    THEN, ELSE or IN that belongs to an IF or LET outside it."""
    depth, ifs, lets = 0, 0, 0
    for m in CUT.finditer(masked, a, b):
        t = m.group(0)
        if t in ('IF', 'LET'):
            if depth == 0:
                if t == 'IF':
                    ifs += 1
                else:
                    lets += 1
        elif t == 'THEN':
            if depth == 0 and ifs == 0:
                b = m.start()
                break
        elif t == 'ELSE':
            if depth == 0:
                if ifs == 0:
                    b = m.start()
                    break
                ifs -= 1
        elif t == 'IN':
            if depth == 0:
                if lets == 0:
                    b = m.start()
                    break
                lets -= 1
        elif t in OPEN:
            depth += 1
        else:
            depth -= 1
            if depth < 0:
                b = m.start()
                break
    return trim(masked, a, b)


def match_kw(masked, pos, open_kw, close_kw):
    """The offset of the close_kw (THEN or IN) that closes the open_kw (IF
    or LET) at pos, past nested ones and brackets; the text's end if none."""
    depth, nest = 0, 0
    for m in re.finditer(r'<<|>>|[()\[\]{}]|\b(?:%s|%s)\b' % (open_kw, close_kw), masked[pos:]):
        t = m.group(0)
        if t == open_kw:
            if depth == 0:
                nest += 1
        elif t == close_kw:
            if depth == 0:
                nest -= 1
                if nest == 0:
                    return pos + m.start()
        elif t in OPEN:
            depth += 1
        else:
            depth -= 1
    return len(masked)


def one_line(s, width=90):
    s = ' '.join(s.split())
    return s if len(s) <= width else s[:width - 3] + '...'


class Model:
    """A model's text read by the marks: its sites, the flips and swaps
    each would get, the env and later lines, and notes on what was not read."""

    def __init__(self, path):
        self.path = path
        self.text = open(path).read()
        self.module = os.path.splitext(os.path.basename(path))[0]
        self.masked, self.comments = mask(self.text)
        self.lines = self.text.split('\n')
        self.ml = self.masked.split('\n')
        self.starts = []
        pos = 0
        for line in self.lines:
            self.starts.append(pos)
            pos += len(line) + 1
        self.env_lines, self.later_lines = set(), {}
        for i, c in self.comments.items():
            if ENV_TAG.match(c):
                self.env_lines.add(i)
            m = LATER_TAG.match(c)
            if m:
                self.later_lines[i] = m.group(1)
        self.region = self.read_regions()
        self.actions = self.read_actions()
        self.notes = []
        self.covered = set()                # primes that no site holds but that change nothing
        self.sites = self.read_sites()
        self.flips = self.read_flips()
        self.swaps = self.read_swaps()
        self.check_tags()
        self.note_primes()
        self.note_keywords()
        self.notes.sort(key=lambda n: (n['line'], n['kind']))

    def note(self, i, kind, text):
        """A place in a region where the tool makes nothing, and says so."""
        self.notes.append(dict(line=i + 1, kind=kind, text=f'line {i + 1}: {text}'))

    def line_of(self, pos):
        return bisect.bisect_right(self.starts, pos) - 1

    def name_place(self, prop):
        """A property TLC names by its place in this module, as the
        definition that holds that place: 'Both (line 9, col 9 to ...)'."""
        m = PLACE.match(prop)
        if not m or m.group(2) != self.module:
            return prop
        for i in range(min(int(m.group(1)), len(self.ml)) - 1, -1, -1):
            d = re.match(r'([A-Za-z_]\w*)\s*(?:\([^)]*\))?\s*==', self.ml[i])
            if d:
                return f'{d.group(1)} ({prop[:prop.index(" of module ")]})'
        return prop

    def read_regions(self):
        out, on = set(), False
        for i, line in enumerate(self.lines):
            s = line.strip()
            if s.startswith('\\* MUTATE-BEGIN'):
                if on:
                    raise SystemExit(f'{self.path}:{i + 1}: MUTATE-BEGIN inside a region')
                on = True
            elif s.startswith('\\* MUTATE-END'):
                if not on:
                    raise SystemExit(f'{self.path}:{i + 1}: MUTATE-END with no MUTATE-BEGIN')
                on = False
            elif on:
                out.add(i)
        if on:
            raise SystemExit(f'{self.path}: a MUTATE-BEGIN has no MUTATE-END')
        if not out:
            raise SystemExit(f'{self.path}: no MUTATE-BEGIN ... MUTATE-END region')
        return out

    def read_actions(self):
        """Names of the definitions that are actions: a primed variable or
        UNCHANGED in the body, or a call of another action. A definition at
        column 0 runs to the next one there; one inside a LET runs while its
        lines are indented past its name."""
        heads = [(i, DEF_ANY.match(l)) for i, l in enumerate(self.ml) if DEF_ANY.match(l)]
        top = [i for i, m in heads if m.start(2) == 0]
        body = {}
        self.defs = {}
        for i, m in heads:
            self.defs.setdefault(m.group(2), []).append(i)
        for i, m in heads:
            k = m.start(2)                      # the name's column
            if k == 0:
                j = next((t for t in top if t > i), len(self.ml))
            else:
                j = i + 1
                while j < len(self.ml) and (not self.ml[j].strip() or
                                            len(self.ml[j]) - len(self.ml[j].lstrip()) > k):
                    j += 1
            text = '\n'.join(self.ml[i:j])
            body[m.group(2)] = body.get(m.group(2), '') + text[text.index('==') + 2:]
        acts = {n for n, b in body.items() if "'" in b or re.search(r'\bUNCHANGED\b', b)}
        grew = True
        while grew:
            grew = False
            for n, b in body.items():
                if n not in acts and any(re.search(r'\b%s\b' % re.escape(a), b) for a in acts):
                    acts.add(n)
                    grew = True
        acts.discard('Upd')
        return acts

    def tag_of(self, line):
        if line in self.env_lines:
            return 'env', None
        if line in self.later_lines:
            return 'later', self.later_lines[line]
        return 'live', None

    def bullets(self):
        rl = sorted(self.region)
        out = []
        for idx, i in enumerate(rl):
            for m in re.finditer(r'/\\', self.ml[i]):
                c = m.start()
                prefix = self.ml[i][:c]
                if prefix.strip() == '':
                    out.append((i, c))
                    continue
                p = prefix.rstrip()
                if not (p.endswith(LEAD_SYM) or LEAD_WORD.search(p)):
                    continue
                if p.endswith('=='):
                    out.append((i, c))
                    continue
                # a sibling: the first later line not indented past this bullet
                nxt = next((j for j in rl[idx + 1:] if self.ml[j].strip() and
                            len(self.ml[j]) - len(self.ml[j].lstrip()) <= c), None)
                if (nxt is not None and self.ml[nxt][:c].strip() == ''
                        and self.ml[nxt][c:c + 2] == '/\\'):
                    out.append((i, c))
        return out

    def item(self, i, c):
        last, j = i, i + 1
        while j in self.region:
            s = self.ml[j]
            if s.strip():
                if len(s) - len(s.lstrip()) <= c:
                    break
                last = j
            j += 1
        a = self.starts[i] + c + 2
        b = self.starts[last] + len(self.ml[last].rstrip())
        return cut_item(self.masked, a, b)

    def read_sites(self):
        sites = []
        bullets = self.bullets()
        heads = {self.starts[i] + c for i, c in bullets}
        for i, c in bullets:
            a, b = self.item(i, c)
            it = self.masked[a:b]
            if not it.strip():
                continue
            if a in heads:
                continue                        # a list of bullets: they are the sites, not it
            um = UPDATE.match(it)
            if re.search(r'\bUNCHANGED\b', it):
                continue                        # its primes, if any, are noted below
            if um and "'" not in it[um.end():]:
                if re.search(r'\bUpd\s*\(', it):
                    self.covered.add(a + it.index("'"))
                    continue                    # its Upd marks are the sites
                var = um.group(1)
                if re.fullmatch(r"%s\s*'\s*=\s*%s" % (var, var), it.strip()):
                    continue                    # v' = v changes nothing: no update
                sites.append(dict(kind='update', form='bullet', start=a, end=b, var=var,
                                  drop=f"{var}' = {var}"))
                continue
            if "'" in it:
                continue                        # a step: its primes in no site are noted below
            called = [] if re.search(r'\bENABLED\b', it) else \
                [x for x in sorted(self.actions) if re.search(r'\b%s\b' % re.escape(x), it)]
            if called:
                # a call of an action: its own text has the sites, if it is in a region
                out = [x for x in called if not any(d in self.region for d in self.defs.get(x, []))]
                if out:
                    self.note(i, 'call', f"{', '.join(out)} {'is an action' if len(out) == 1 else 'are actions'}"
                              ' defined outside the marked regions, so nothing in '
                              f"{'it' if len(out) == 1 else 'them'} is mutated: {self.code(i)}")
                continue
            sites.append(dict(kind='guard', form='bullet', start=a, end=b, drop='TRUE'))
        for i in sorted(self.region):
            for m in re.finditer(r'\bUpd\s*\(', self.ml[i]):
                o = self.starts[i] + m.end() - 1
                c = close_of(self.masked, o)
                if re.match(r'\s*==', self.masked[c + 1:c + 20]):
                    continue                    # the definition of Upd
                args = top_split(self.masked, o + 1, c)
                if len(args) != 2:
                    raise SystemExit(f'{self.path}:{i + 1}: Upd needs two arguments, old and new')
                old = self.text[args[0][0]:args[0][1]].strip()
                sites.append(dict(kind='update', form='upd', start=self.starts[i] + m.start(),
                                  end=c + 1, new=args[1],
                                  drop=old if SIMPLE.match(old) else f'({old})'))
        sites.sort(key=lambda s: (s['start'], -s['end']))
        width = max(2, len(str(len(sites))))
        for k, s in enumerate(sites, 1):
            s['id'] = f's{k:0{width}d}'
            s['line'] = self.line_of(s['start']) + 1
            s['last'] = self.line_of(s['end'] - 1) + 1
            s['tag'], s['slice'] = self.tag_of(s['line'] - 1)
            s['text'] = one_line(self.text[s['start']:s['end']])
        return sites

    def in_site(self, pos):
        return any(s['start'] <= pos < s['end'] for s in self.sites)

    def note_primes(self):
        """Every primed variable in a region that no site holds gets a
        note, one a line: no update of it is made there. v' = v is left
        out: it changes nothing, so there is nothing to drop."""
        names = {}
        for i in sorted(self.region):
            for m in re.finditer("'", self.ml[i]):
                pos = self.starts[i] + m.start()
                if pos in self.covered or self.in_site(pos):
                    continue
                v = re.search(r'([A-Za-z_]\w*)\s*$', self.ml[i][:m.start()])
                if v:
                    same = re.match(r"\s*=\s*%s\b(.*)" % re.escape(v.group(1)), self.ml[i][m.end():])
                    if same and re.match(r'\s*($|/\\|\\/|\)|\]|\}|>>|,|\bIN\b|\bTHEN\b|\bELSE\b)',
                                         same.group(1)):
                        continue                # v' = v
                name = (v.group(1) if v else 'a value') + "'"
                if name not in names.setdefault(i, []):
                    names[i].append(name)
        for i, ns in sorted(names.items()):
            self.note(i, 'primed', f"{', '.join(ns)} {'is' if len(ns) == 1 else 'are'} in no site, "
                      f'so no update of {"it" if len(ns) == 1 else "them"} is made here: {self.code(i)}')

    def note_keywords(self):
        """An IF, CASE or LET in a region that no site holds or covers gets
        a note: an IF whose condition holds no site, a LET whose
        definitions hold none, a CASE in no site."""
        for i in sorted(self.region):
            for m in re.finditer(r'\b(IF|CASE|LET)\b', self.ml[i]):
                pos = self.starts[i] + m.start()
                if self.in_site(pos):
                    continue
                kw = m.group(1)
                if kw in ('IF', 'LET'):
                    end = match_kw(self.masked, pos, kw, 'THEN' if kw == 'IF' else 'IN')
                    if any(pos < s['start'] < end for s in self.sites):
                        continue
                what = {'IF': 'an IF in no site, whose condition holds no site, so its condition is',
                        'LET': 'a LET in no site, whose definitions hold no site, so they are',
                        'CASE': 'a CASE in no site, so its arms are'}[kw]
                self.note(i, kw.lower(), f'{what} not mutated: {self.code(i)}')

    def owner(self, a, b):
        """The smallest site whose text holds offsets a to b."""
        best = None
        for s in self.sites:
            if s['start'] <= a and b <= s['end']:
                if best is None or s['end'] - s['start'] < best['end'] - best['start']:
                    best = s
        return best

    def read_flips(self):
        out = []
        for i in sorted(self.region):
            for m in OPS.finditer(self.ml[i]):
                t = m.group(0)
                if t not in FLIP:
                    continue
                if i in self.env_lines:
                    continue
                a = self.starts[i] + m.start()
                s = self.owner(a, a + len(t))
                if s is None:
                    self.note(i, 'comparison', f'a comparison in no site, so it is not '
                              f'flipped: {self.code(i)}')
                    continue
                out.append(dict(site=s['id'], pos=a, end=a + len(t), old=t, new=FLIP[t],
                                line=i + 1, later=self.later_lines.get(i)))
        return out

    def read_swaps(self):
        """Pairs of entries whose order has a meaning, inside an update."""
        groups = []
        for i in sorted(self.region):
            for m in re.finditer(r'\\o\s*(<<)', self.ml[i]):
                o = self.starts[i] + m.start(1)
                c = close_of(self.masked, o)
                ent = [e for e in top_split(self.masked, o + 2, c) if e[0] < e[1]]
                groups.append(('entries', o, c + 2, ent, i))
            for m in re.finditer(r'\bEXCEPT\b', self.ml[i]):
                a = self.starts[i] + m.end()
                parts = top_split(self.masked, a, len(self.masked))
                parts = [p for p in parts if self.masked[p[0]:p[0] + 1] == '!']
                if parts:
                    groups.append(('parts', parts[0][0], parts[-1][1], parts, i))
        out, count = [], {}
        for what, a, b, ent, i in groups:
            if len(ent) < 2 or i in self.env_lines:
                continue
            # The swap belongs to the update list: the update site that holds
            # it, or else every Upd mark inside it. It is made when any of
            # them is a rule.
            s = self.owner(a, b)
            own = [s] if s is not None else [x for x in self.sites if a <= x['start'] and x['end'] <= b]
            own = [x for x in own if x['kind'] == 'update']
            if not own:
                continue
            for x in range(len(ent)):
                for y in range(x + 1, len(ent)):
                    tx = self.text[ent[x][0]:ent[x][1]]
                    ty = self.text[ent[y][0]:ent[y][1]]
                    if ' '.join(tx.split()) == ' '.join(ty.split()):
                        continue                # the same text: no change
                    k = count[own[0]['id']] = count.get(own[0]['id'], 0) + 1
                    out.append(dict(id=f"{own[0]['id']}.swap{k}", sites=[o['id'] for o in own],
                                    text=own[0]['text'], what=what, x=x + 1, y=y + 1,
                                    edits=[(ent[x][0], ent[x][1], ty), (ent[y][0], ent[y][1], tx)],
                                    line=i + 1, later=self.later_lines.get(i)))
        return out

    def check_tags(self):
        """A tag on a line that goes on with a site begun above is refused:
        it would change what that site's flips are, but not the site. A tag
        on a line where no site starts and no comparison sits does nothing,
        and gets a note."""
        used = {s['line'] - 1 for s in self.sites}
        for i in sorted(self.env_lines | set(self.later_lines)):
            if i not in self.region or i in used:
                continue
            on = [s for s in self.sites if s['line'] - 1 < i < s['last']]
            if on:
                raise SystemExit(f"{self.path}:{i + 1}: a tag on a line that goes on with the site begun "
                                 f"on line {on[0]['line']}; put the tag on the line where the site starts")
            if any(m.group(0) in FLIP for m in OPS.finditer(self.ml[i])):
                continue
            self.note(i, 'tag', f'a tag on a line that starts no site: {self.code(i)}')

    def code(self, i):
        """Line i as written, without its comment, on one line."""
        c = self.comments.get(i)
        line = self.lines[i][:len(self.lines[i]) - len(c)] if c else self.lines[i]
        return one_line(line, 70)

    def apply(self, edits):
        """The text with the edits made. Each replaced span keeps its line
        breaks and the indent after each, so TLC's line numbers in a mutant
        are the model's."""
        text = self.text
        for a, b, new in sorted(edits, reverse=True):
            old = text[a:b]
            if '\n' in old and '\n' not in new:
                new += ''.join('\n' + re.match(r'[ \t]*', l).group(0) for l in old.split('\n')[1:])
            text = text[:a] + new + text[b:]
        return text

    def mutants_of(self, s):
        """Every mutant that site s owns: its drop, its flips, its swaps."""
        out = [dict(id=f"{s['id']}.drop", site=s['id'], kind='drop-' + s['kind'], line=s['line'],
                    change='', desc=f"drop: {s['text']}",
                    edits=[(s['start'], s['end'], s['drop'])], later=s['slice'])]
        k = 0
        for f in self.flips:
            if f['site'] == s['id']:
                k += 1
                out.append(dict(id=f"{s['id']}.flip{k}", site=s['id'], kind='flip', line=f['line'],
                                change=f"{f['old']} to {f['new']}",
                                desc=f"{f['old']} to {f['new']} in: {self.code(f['line'] - 1)}",
                                edits=[(f['pos'], f['end'], f['new'])],
                                later=f['later'] or s['slice']))
        return out

    def swap_mutant(self, w):
        """The mutant of one swap of an update list."""
        first = next(s for s in self.sites if s['id'] == w['sites'][0])
        return dict(id=w['id'], site=w['sites'][0], sites=w['sites'], kind='swap', line=w['line'],
                    change=f"{w['what']} {w['x']} and {w['y']}",
                    desc=f"swap {w['what']} {w['x']} and {w['y']} in: {w['text']}",
                    edits=w['edits'], later=w['later'] or first['slice'])

    def all_mutants(self):
        """Every mutant the tool would make if each site were a rule, with
        the text of the site it is listed under (env sites make none)."""
        out = [(m, s['text']) for s in self.sites if s['tag'] != 'env' for m in self.mutants_of(s)]
        env = {s['id'] for s in self.sites if s['tag'] == 'env'}
        out += [(self.swap_mutant(w), w['text']) for w in self.swaps if not set(w['sites']) <= env]
        return out

# ---------------------------------------------------------------------------
# Running TLC
# ---------------------------------------------------------------------------

TIMEOUT = 'MUTANTS-TIMEOUT:'      # put after TLC's output when the limit kills it
DIST = re.compile(r'([\d,]+) states generated, ([\d,]+) distinct states found')
NOPARSE = re.compile(r'\*\*\*Parse Error\*\*\*|Semantic errors|Fatal errors while parsing|'
                     r'Lexical error|could not be parsed|Parsing or semantic analysis failed')
# Every line TLC prints when a property breaks (its message table), with the
# name the tool keeps. A property is named by its name, or by its place:
# "line 9, col 9 to line 9, col 18 of module M" (a part of a PROPERTY that
# is a conjunction, or an ASSUME with no name). WHOLE marks the reports that
# need the whole state graph, which a run that reached its cap did not see.
BROKE = [
    (re.compile(r'^Error: Invariant (.+?) is violated(?: by the initial state:|\.)', re.M), '{}', False),
    (re.compile(r'^Error: Action property (.+?) is violated\.', re.M), '{}', False),
    (re.compile(r'^Error: Property (.+?) is violated by the initial state:', re.M), '{}', False),
    (re.compile(r'^Error: Temporal property (.+?) was violated\.', re.M), '{}', True),
    (re.compile(r'^Error: Temporal properties (.+?) were violated\.', re.M), '{}', True),
    (re.compile(r'^Error: Temporal properties were violated\.', re.M), 'temporal', True),
    (re.compile(r'^Error: Deadlock reached\.', re.M), 'deadlock', False),
    (re.compile(r'^Error: Assumption (.+?) is false\.', re.M), 'ASSUME {}', False),
    (re.compile(r'^Error: Postcondition (.+?) at .+ is false\.', re.M), 'POSTCONDITION {}', True),
    (re.compile(r'^Error: The first argument of Assert evaluated to FALSE[^\n]*\n?([^\n]*)', re.M),
     'Assert {}', False),
]
# TLC's exit codes (EC.ExitStatus): a broken property, TLC unable to
# evaluate the spec, and the spec or cfg not parsed.
EXIT_BROKE = (10, 11, 12, 13, 14)
EXIT_EVAL = (75, 76, 77, 255)       # 255: TLC could not evaluate a temporal property, too
EXIT_PARSE = (150, 151)
# Java or TLC stopped for its own reasons: the JVM did not start, memory or
# stack ran out. More memory, more stack or more time may let the run end.
JVM = re.compile(r'Could not create the Java Virtual Machine|Error occurred during initialization of VM|'
                 r'Could not reserve enough space|insufficient memory for the Java Runtime|'
                 r'OutOfMemoryError|Java ran out of memory|Out Of Memory|StackOverflowError')


def classify(out, cap=None, code=None):
    """One TLC run's verdict: caught (with the property), ill-formed,
    unbounded, holds, timeout, no-parse or tlc-failed; and the TLC line.
    code is TLC's exit code (negative for a signal), None if not known."""
    d = DIST.findall(out)
    distinct = int(d[-1][1].replace(',', '')) if d else None
    steps = len(re.findall(r'^State \d+:', out, re.M))
    lines = [l for l in out.splitlines() if l.strip()]
    capped = bool(cap) and distinct is not None and distinct >= cap
    if TIMEOUT in out:
        return dict(verdict='timeout', distinct=distinct, line=lines[-1][len(TIMEOUT):].strip())
    if NOPARSE.search(out) or code in EXIT_PARSE:
        err = [l for l in lines if re.search(r'rror|line \d+', l)][:3]
        return dict(verdict='no-parse', line=' / '.join(err))
    hits = [(m.start(), m, name, whole) for rx, name, whole in BROKE for m in [rx.search(out)] if m]
    if hits:
        _, m, name, whole = min(hits, key=lambda h: h[0])
        prop = name.format(*(g.strip() for g in m.groups()))
        line = one_line(m.group(0), 200)
        if whole and capped:
            # the cap cut the graph, and a cut can make a false liveness failure
            return dict(verdict='unbounded', distinct=distinct,
                        line=f'{line} (not trusted: the search reached the cap)')
        return dict(verdict='caught', prop=prop, depth=steps, line=line)
    if code in EXIT_BROKE:
        raise SystemExit(f"TLC's exit code {code} says a property broke, but no line of its output "
                         'says so in a form this tool reads. The tool must learn the form. '
                         'Its last lines: ' + one_line(' / '.join(lines[-6:]), 400))
    m = JVM.search(out)
    if m:
        k = next(i for i, l in enumerate(lines) if JVM.search(l))
        return dict(verdict='tlc-failed', line=one_line(' '.join(lines[k:k + 2]), 200))
    if code is not None and code < 0:
        return dict(verdict='tlc-failed', line=f'TLC was stopped by signal {-code}')
    if 'No error has been found' in out and code in (0, None):
        line = next((l.strip() for l in lines if DIST.search(l)), '')
        if capped:
            return dict(verdict='unbounded', distinct=distinct, line=line)
        return dict(verdict='holds', distinct=distinct, line=line)
    if 'Error:' in out and (code is None or code in EXIT_EVAL):
        k = next(i for i, l in enumerate(lines) if 'Error:' in l)
        j = next((i for i in range(k + 1, len(lines))
                  if lines[i].startswith(('Error:', 'State 1'))), len(lines))
        msg = lines[k:j]
        e = next((i for i, l in enumerate(msg) if l.startswith('The exception was a')), None)
        if e is not None:
            msg = [msg[e][len('The exception was a'):]] + msg[e + 1:]
        return dict(verdict='ill-formed', depth=steps, line=one_line(' '.join(msg), 200))
    return dict(verdict='tlc-failed', line=f'exit {code}: ' + one_line(' '.join(lines[-3:]), 200))


def blake(data):
    return hashlib.blake2b(data, digest_size=16).digest()


NODE = re.compile(r'^(-?\d+) \[label="((?:[^"\\]|\\.)*)"(,style = filled)?')
EDGE = re.compile(r'^(-?\d+) -> (-?\d+)')


def read_graph(path):
    """TLC's dot file as sets: the first states, the states, the steps.
    A state is its printed value; a step from a state to itself is a
    stuttering step, which every TLA+ spec allows, so it is left out."""
    ids, init, raw = {}, set(), []
    with open(path, errors='replace') as f:
        for line in f:
            m = EDGE.match(line)
            if m:
                if m.group(1) != m.group(2):
                    raw.append((m.group(1), m.group(2)))
                continue
            m = NODE.match(line)
            if m:
                h = blake(m.group(2).encode())
                ids[m.group(1)] = h
                if m.group(3):
                    init.add(h)
    edges = {blake(ids[a] + ids[b]) for a, b in raw if a in ids and b in ids}
    return dict(init=init, states=set(ids.values()), steps=edges)


class Tlc:
    def __init__(self, model, cfgs, work, limit, workers, cap):
        self.model, self.cfgs, self.work = model, cfgs, work
        self.limit, self.workers, self.cap = limit, workers, cap
        self.jar = os.environ.get('TLA_JAR')
        if not self.jar or not os.path.exists(self.jar):
            raise SystemExit('set TLA_JAR to the path of tla2tools.jar')
        self.mem = os.environ.get('JAVA_MEM', '-Xmx2g').split()
        self.heavy = os.environ.get('HEAVY', '').split()
        self.version = None
        self.graphs = {}

    def prepare(self, name, text):
        d = os.path.join(self.work, name)
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
        src = os.path.dirname(os.path.abspath(self.model.path))
        for f in os.listdir(src):
            if f.endswith('.tla') and f != self.model.module + '.tla':
                shutil.copy(os.path.join(src, f), d)
        with open(os.path.join(d, self.model.module + '.tla'), 'w') as f:
            f.write(text)
        with open(os.path.join(d, WRAP + '.tla'), 'w') as f:
            f.write(f'---- MODULE {WRAP} ----\nEXTENDS {self.model.module}, TLC\n'
                    f'CONSTANT MutantsCapN\n'
                    f'MutantsCap == TLCGet("distinct") < MutantsCapN\n====\n')
        return d

    def run(self, d, bound, cap=None, dump=False):
        cfg_text = self.cfgs[bound][1].rstrip('\n') + '\n'
        cfg_text += f'CONSTANTS MutantsCapN = {int(cap or 0)}\n'
        if cap:
            cfg_text += 'CONSTRAINT MutantsCap\n'
        cfg = os.path.join(d, f'{bound}.cfg')
        with open(cfg, 'w') as f:
            f.write(cfg_text)
        meta = os.path.join(d, f'meta-{bound}')
        dot = os.path.join(d, f'{bound}.dot')
        cmd = (self.heavy + ['java'] + self.mem +
               ['-XX:+UseParallelGC', '-cp', self.jar, 'tlc2.TLC', '-workers', str(self.workers),
                '-noGenerateSpecTE', '-metadir', meta])
        if dump:
            cmd += ['-dump', 'dot', dot]
        cmd += ['-config', cfg, WRAP + '.tla']
        t0 = time.time()
        p = subprocess.Popen(cmd, cwd=d, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                             text=True, start_new_session=True)
        try:
            out, _ = p.communicate(timeout=self.limit)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            out, _ = p.communicate()
            out += f'\n{TIMEOUT} no end within {self.limit} s\n'
        secs = round(time.time() - t0, 1)
        with open(os.path.join(d, f'{bound}{".dump" if dump else ""}.out'), 'w') as f:
            f.write(out)
        shutil.rmtree(meta, ignore_errors=True)
        if self.version is None:
            m = re.search(r'TLC2 Version (\S+)', out)
            self.version = m.group(1) if m else None
        r = classify(out, cap, p.returncode)
        if r['verdict'] == 'caught':
            r['prop'] = self.model.name_place(r['prop'])
        r['secs'] = secs
        if dump:
            r['graph'] = read_graph(dot) if r['verdict'] == 'holds' else None
            if os.path.exists(dot):
                os.remove(dot)
        return r

    def original_graph(self, bound):
        if bound not in self.graphs:
            d = self.prepare('model', self.model.text)
            r = self.run(d, bound, dump=True)
            if r['verdict'] != 'holds':
                raise SystemExit(f'the model gave {r["verdict"]} on {bound} when its graph was dumped')
            self.graphs[bound] = r['graph']
        return self.graphs[bound]

# ---------------------------------------------------------------------------
# Judging one mutant
# ---------------------------------------------------------------------------

LATER_ORDER = ('ill-formed', 'unbounded', 'timeout', 'tlc-failed')


def judge(tlc, model, base, m):
    """Run mutant m on each bound in order, stopping at the first that
    catches it; then, if every bound held, the equivalence check."""
    d = tlc.prepare(m['id'], model.apply(m['edits']))
    runs = []
    for bound in tlc.cfgs:
        cap = tlc.cap * base[bound]['distinct']
        r = tlc.run(d, bound, cap=cap)
        r['bound'] = bound
        runs.append(r)
        if r['verdict'] == 'no-parse':
            raise SystemExit(f"mutant {m['id']} ({m['desc']}) does not parse: {r['line']}\n"
                             f'the marks were read wrong near line {m["line"]}; see {d}')
        if r['verdict'] == 'caught':
            return dict(cls='caught', by=f"{bound}: {r['prop']}", runs=runs)
    for v in LATER_ORDER:
        hit = [r for r in runs if r['verdict'] == v]
        if hit:
            return dict(cls=v, at=hit[0]['bound'], runs=runs)
    check = []
    same = True
    for r in runs:
        bound = r['bound']
        o = base[bound]['distinct']
        row = dict(bound=bound, states=[o, r['distinct']])
        if r['distinct'] != o:
            row['same'] = False
            row['graph'] = 'not needed: the state counts differ'
            check.append(row)
            same = False
            break
        g0 = tlc.original_graph(bound)
        g1 = tlc.run(d, bound, cap=tlc.cap * o, dump=True)['graph']
        if g1 is None:
            raise SystemExit(f"mutant {m['id']} did not hold again on {bound} when dumped")
        row.update(init=[len(g0['init']), len(g1['init'])], steps=[len(g0['steps']), len(g1['steps'])],
                   only_model=dict(init=len(g0['init'] - g1['init']),
                                   states=len(g0['states'] - g1['states']),
                                   steps=len(g0['steps'] - g1['steps'])),
                   only_mutant=dict(init=len(g1['init'] - g0['init']),
                                    states=len(g1['states'] - g0['states']),
                                    steps=len(g1['steps'] - g0['steps'])))
        row['same'] = (g0['init'] == g1['init'] and g0['states'] == g1['states']
                       and g0['steps'] == g1['steps'])
        check.append(row)
        if not row['same']:
            same = False
            break
    return dict(cls='equivalent' if same else 'survived', runs=runs, check=check)


def strip_runs(res):
    for r in res['runs']:
        r.pop('graph', None)
    return res

# ---------------------------------------------------------------------------
# The score
# ---------------------------------------------------------------------------

DROPS = ('drop-guard', 'drop-update')
UNFINISHED = ('tlc-failed', 'timeout')   # a site's drop that checked no property
CLASSES = ('caught', 'ill-formed', 'unbounded', 'timeout', 'tlc-failed', 'survived',
           'equivalent', 'frame-dead')


def score(muts):
    """caught / (made - equivalent - frame-dead), from (class, kind) pairs."""
    def part(sel):
        sel = list(sel)
        made = len(sel)
        eq = sum(1 for c, k in sel if c == 'equivalent')
        fd = sum(1 for c, k in sel if c == 'frame-dead')
        caught = sum(1 for c, k in sel if c == 'caught')
        n = made - eq - fd
        by = {c: sum(1 for x, k in sel if x == c) for c in CLASSES}
        return dict(made=made, equivalent=eq, frame_dead=fd, caught=caught, of=n,
                    pct=round(100.0 * caught / n, 1) if n else None, classes=by)
    out = part(muts)
    out['drops'] = part((c, k) for c, k in muts if k in DROPS)
    out['others'] = part((c, k) for c, k in muts if k not in DROPS)
    out['ok'] = out['of'] > 0 and 100 * out['caught'] >= BAR * out['of']
    return out


def pct(p):
    return '-' if p is None else f'{p:.1f} %'

# ---------------------------------------------------------------------------
# The steps
# ---------------------------------------------------------------------------

def sha(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def inputs(model, cfgs, args, jar):
    """All that a run's results depend on: each .tla file in the model's
    folder (they are all copied in for TLC), the cfgs in their order,
    --limit, --cap, --workers, JAVA_MEM, the TLC jar's bytes and this
    tool's own text. --resume keeps old results only when all are the same."""
    src = os.path.dirname(os.path.abspath(model.path))
    return {
        'files': {f: sha(os.path.join(src, f)) for f in sorted(os.listdir(src)) if f.endswith('.tla')},
        'cfgs': [[os.path.basename(p), hashlib.sha256(text.encode()).hexdigest()]
                 for p, text in cfgs.values()],
        '--limit': args.limit, '--cap': args.cap, '--workers': args.workers,
        'JAVA_MEM': os.environ.get('JAVA_MEM', '-Xmx2g'),
        'TLA_JAR': sha(jar),
        'mutants.py': sha(TOOL),
    }


def changed_inputs(old, new):
    """Words that name each input in which old and new differ."""
    out = []
    of, nf = old.get('files', {}), new['files']
    for f in sorted(set(of) | set(nf)):
        if f not in of:
            out.append(f"{f} is new in the model's folder")
        elif f not in nf:
            out.append(f"{f} is gone from the model's folder")
        elif of[f] != nf[f]:
            out.append(f'{f} changed')
    oc, nc = old.get('cfgs', []), new['cfgs']
    if [c[0] for c in oc] != [c[0] for c in nc]:
        out.append('the cfgs were ' + ', '.join(c[0] for c in oc) + ', now '
                   + ', '.join(c[0] for c in nc))
    else:
        out += [f'{c[0]} changed' for c, d in zip(oc, nc) if c[1] != d[1]]
    for k in ('--limit', '--cap', '--workers', 'JAVA_MEM'):
        if old.get(k) != new[k]:
            out.append(f'{k} was {old.get(k)}, now {new[k]}')
    if old.get('TLA_JAR') != new['TLA_JAR']:
        out.append("the TLC jar (TLA_JAR) is not the same file")
    if old.get('mutants.py') != new['mutants.py']:
        out.append('mutants.py, this tool, changed')
    return out


def save(path, data):
    tmp = path + '.tmp'
    with open(tmp, 'w') as f:
        json.dump(data, f, indent=1)
    os.replace(tmp, path)


def load_cfgs(paths):
    cfgs = {}
    for p in paths:
        name = os.path.splitext(os.path.basename(p))[0]
        if name in cfgs:
            raise SystemExit(f'two cfgs named {name}')
        cfgs[name] = (p, open(p).read())
    return cfgs


def say(*a):
    print(*a, flush=True)


def go(args, full):
    model = Model(args.model)
    name = args.name or model.module
    if not args.cfg:
        raise SystemExit('give each bound with --cfg, in the order to run them')
    cfgs = load_cfgs(args.cfg)
    out = os.path.abspath(args.out or os.path.join(HERE, 'target', name, 'out'))
    work = os.path.abspath(args.work or os.path.join(HERE, 'target', name, 'work'))
    os.makedirs(out, exist_ok=True)
    os.makedirs(work, exist_ok=True)
    jpath = os.path.join(out, 'mutants.json')
    tlc = Tlc(model, {k: v for k, v in cfgs.items()}, work, args.limit, args.workers, args.cap)
    inp = inputs(model, cfgs, args, tlc.jar)
    old = {}
    if args.resume and os.path.exists(jpath):
        old = json.load(open(jpath))
        if 'inputs' not in old:
            raise SystemExit(f'{jpath} was made by an older mutants.py, which kept no record of '
                             'its inputs; run without --resume to start again')
        diff = changed_inputs(old['inputs'], inp)
        if diff:
            raise SystemExit(f'{jpath} was made from other inputs, so --resume is refused: '
                             + '; '.join(diff) + '. Run without --resume to start again')
    data = dict(model=name, file=os.path.relpath(os.path.abspath(args.model), os.getcwd()),
                inputs=inp,
                bounds=[dict(name=k, cfg=os.path.relpath(os.path.abspath(v[0]), os.getcwd()))
                        for k, v in cfgs.items()],
                settings=dict(cap=args.cap, limit=args.limit, workers=args.workers,
                              java=' '.join(tlc.mem)),
                notes=model.notes)
    # 1. the model itself, on each bound
    base = old.get('original') or {}
    for bound in cfgs:
        if bound in base:
            continue
        d = tlc.prepare('model', model.text)
        r = tlc.run(d, bound)
        if r['verdict'] != 'holds':
            raise SystemExit(f'the model itself gives {r["verdict"]} on {bound}: {r["line"]}\n'
                             'the mutants need a model whose properties hold on every bound')
        base[bound] = dict(distinct=r['distinct'], secs=r['secs'], line=r['line'])
        say(f'model {bound}: holds, {r["distinct"]} states ({r["secs"]} s)')
    data['original'] = base
    data['settings']['tlc'] = tlc.version or old.get('settings', {}).get('tlc')
    # 2. the ablation
    done_sites = {s['id']: s for s in old.get('sites', []) if 'ablation' in s}
    sites = []
    data['sites'] = sites
    for s in model.sites:
        rec = {k: s[k] for k in ('id', 'kind', 'line', 'text', 'tag', 'slice')}
        sites.append(rec)
        if s['tag'] == 'env':
            continue
        # A later site is dropped too: its tag says the frame never reaches
        # it, which holds only if its drop is equivalent on every bound.
        prev = done_sites.get(s['id'])
        if prev and prev['text'] == s['text'] and prev['tag'] == s['tag']:
            rec['ablation'] = prev['ablation']
        else:
            m = model.mutants_of(s)[0]
            rec['ablation'] = strip_runs(judge(tlc, model, base, m))
            save(jpath, data)
        a = rec['ablation']
        if s['tag'] == 'later':
            rec['rule'] = False
            rec['tag_ok'] = a['cls'] == 'equivalent'
            say(f"{s['id']} {s['kind']} line {s['line']}: later ({s['slice']}), "
                + ('tag accepted: its drop is equivalent' if rec['tag_ok']
                   else f"TAG REFUSED: its drop is {a['cls']}" + (f" ({a['by']})" if a.get('by') else ''))
                + f" -- {s['text']}")
            continue
        rec['rule'] = a['cls'] == 'caught'
        say(f"{s['id']} {s['kind']} line {s['line']}: "
            + (f"rule ({a['by']})" if rec['rule']
               else f"UNFINISHED: {a['cls']}" if a['cls'] in UNFINISHED
               else f"not a rule: {a['cls']}") + f" -- {s['text']}")
    save(jpath, data)
    rules = [s for s in sites if s.get('rule')]
    live = [s for s in sites if s['tag'] == 'live']
    # A drop that ended tlc-failed or timeout broke no property, but no
    # property was checked either: the site may still be a rule. Such an
    # ablation is unfinished, and no ok line is given until it is run again.
    problems = []
    unfinished = [s for s in live if s['ablation']['cls'] in UNFINISHED]
    if unfinished:
        problems.append('ablation unfinished: '
                        + ', '.join(f"line {s['line']} ({s['ablation']['cls']})" for s in unfinished)
                        + '; run them again with more time or memory')
    refused = [s for s in sites if s['tag'] == 'later' and not s['tag_ok']]
    if refused:
        problems.append('later tag refused: ' + ', '.join(
            f"line {s['line']} (drop: {s['ablation']['cls']}"
            + (f" by {s['ablation']['by']}" if s['ablation'].get('by') else '') + ')' for s in refused))
    data['problems'] = problems
    if not full:
        write_md(out, data, model, None)
        tal = {c: sum(1 for s in live if s['ablation']['cls'] == c and not s['rule'])
               for c in ('equivalent', 'survived', 'ill-formed', 'unbounded', 'timeout', 'tlc-failed')}
        line = (f"{'FAIL' if problems else 'ok'} ablate {name}: sites {len(live)}, rules {len(rules)} "
                f"(guards {sum(1 for s in rules if s['kind'] == 'guard')}, "
                f"updates {sum(1 for s in rules if s['kind'] == 'update')}); not rules: "
                + ', '.join(f'{k} {v}' for k, v in tal.items())
                + f"; env {sum(1 for s in sites if s['tag'] == 'env')}, "
                f"later {sum(1 for s in sites if s['tag'] == 'later')}"
                + ''.join(f'; {x}' for x in problems))
        data['line'] = line
        save(jpath, data)
        say(line)
        return data, line, not problems
    # 3. the mutants of the rules, and the frame-dead lines' mutants
    done_muts = {m['id']: m for m in old.get('mutants', [])}
    muts = []
    data['mutants'] = muts
    recs = {x['id']: x for x in sites}

    def mine(s):
        """The mutants listed under site s: its drop and flips if it is a
        rule or later, and each swap of an update list it heads, made when
        any site of that list is a rule (or frame-dead when all are later)."""
        out = []
        if s['tag'] == 'later' or (s['tag'] == 'live' and recs[s['id']].get('rule')):
            out += [(m, s['tag'] == 'later') for m in model.mutants_of(s)]
        for w in model.swaps:
            if w['sites'][0] != s['id']:
                continue
            own = [recs[x] for x in w['sites']]
            if all(o['tag'] == 'later' for o in own):
                out.append((model.swap_mutant(w), True))
            elif any(o['tag'] == 'live' and o.get('rule') for o in own):
                out.append((model.swap_mutant(w), False))
        return out
    for s in model.sites:
        if s['tag'] == 'env':
            continue
        for m, dead in mine(s):
            row = {k: m[k] for k in ('id', 'site', 'kind', 'line', 'change', 'desc')}
            muts.append(row)
            if dead or m['later']:
                row.update(cls='frame-dead', slice=m['later'] or s['slice'])
                continue
            prev = done_muts.get(m['id'])
            if m['kind'] in DROPS:
                res = recs[s['id']]['ablation']
            elif prev and prev['desc'] == m['desc'] and 'cls' in prev:
                res = {k: prev[k] for k in ('cls', 'by', 'at', 'runs', 'check') if k in prev}
            else:
                res = strip_runs(judge(tlc, model, base, m))
            row.update(res)
            save(jpath, data)
            say(f"{m['id']} {m['kind']} line {m['line']}: {res['cls']}"
                + (f" ({res['by']})" if res.get('by') else f" (at {res['at']})" if res.get('at') else '')
                + f" -- {m['desc']}")
    sc = score([(m['cls'], m['kind']) for m in muts])
    sc['rules'] = len(rules)
    data['score'] = sc
    write_md(out, data, model, sc)
    d, o = sc['drops'], sc['others']
    say(f"drops: made {d['made']}, frame-dead {d['frame_dead']}, caught {d['caught']} of {d['of']} "
        f"({pct(d['pct'])}); flips and swaps: made {o['made']}, equivalent {o['equivalent']}, "
        f"frame-dead {o['frame_dead']}, caught {o['caught']} of {o['of']} ({pct(o['pct'])})")
    ok = sc['ok'] and not problems
    line = (f"{'ok' if ok else 'FAIL'} mutants {name}: rules {sc['rules']}, made {sc['made']}, "
            f"equivalent {sc['equivalent']}, frame-dead {sc['frame_dead']}, caught {sc['caught']} "
            f"of {sc['of']} ({pct(sc['pct'])}), bar {BAR} %; flips and swaps {o['caught']} "
            f"of {o['of']} ({pct(o['pct'])})"
            + ''.join(f'; {x}' for x in problems))
    data['line'] = line
    save(jpath, data)
    say(line)
    return data, line, ok

# ---------------------------------------------------------------------------
# The table a person reads
# ---------------------------------------------------------------------------

def cell(s):
    return str(s).replace('|', '\\|')


def how(r):
    if r.get('by'):
        return r['by']
    if r.get('cls') == 'frame-dead':
        return f"counted at {r.get('slice')}"
    if r.get('check'):
        parts = []
        for c in r['check']:
            if 'graph' in c:
                parts.append(f"{c['bound']}: {c['states'][0]} states, mutant {c['states'][1]}")
            elif 'steps' not in c:
                parts.append(f"{c['bound']}: {c['states'][0]} states each, no graph compared")
            elif c['same']:
                parts.append(f"{c['bound']}: same graph ({c['states'][0]} states, "
                             f"{c['steps'][0]} steps)")
            else:
                om, ou = c['only_model'], c['only_mutant']
                parts.append(f"{c['bound']}: {c['states'][0]} states each; only in the model "
                             f"{om['states']} states, {om['steps']} steps; only in the mutant "
                             f"{ou['states']} states, {ou['steps']} steps")
        return '; '.join(parts)
    if r.get('at'):
        run = next(x for x in r['runs'] if x['bound'] == r['at'])
        return f"{r['at']}: {run.get('line', '')}"
    return ''


def write_md(out, data, model, sc):
    L = [f"# Mutants of {data['model']}", '',
         'Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 '
         '(c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.', '']
    st = data['settings']
    L.append(f"- Model: `{data['file']}`")
    L.append('- Bounds, in the order run: ' + ', '.join(
        f"`{b['name']}` ({data['original'][b['name']]['distinct']} states)" for b in data['bounds']))
    L.append(f"- A run that passes {st['cap']:g} times the model's states on its bound, with nothing "
             f"broken, is unbounded. Limit: {st['limit']} s a run. TLC workers: {st['workers']}. "
             f"TLC {st.get('tlc')}.")
    L.append('')
    for x in data.get('problems', []):
        L.append(f'**FAIL: {cell(x)}.**')
        L.append('')
    if sc:
        o = sc['others']
        ok = sc['ok'] and not data.get('problems')
        L.append(f"**{'ok' if ok else 'FAIL'}: caught {sc['caught']} of {sc['of']} "
                 f"({pct(sc['pct'])}), bar {BAR} %; flips and swaps {o['caught']} of {o['of']} "
                 f"({pct(o['pct'])}).** Rules {sc['rules']}, made {sc['made']}, "
                 f"equivalent {sc['equivalent']}, frame-dead {sc['frame_dead']}. A rule's own drop is "
                 'caught by construction, so the bar is read on the whole, and the flips and swaps '
                 'are also given apart.')
        L.append('')
        L.append('| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded '
                 '| timeout | tlc-failed | survived | caught of scored |')
        L.append('|---|---|---|---|---|---|---|---|---|---|---|---|')
        for label, p in (('drops (guards and updates)', sc['drops']),
                         ('flips and swaps', sc['others']), ('**all**', sc)):
            c = p['classes']
            L.append(f"| {label} | {p['made']} | {p['frame_dead']} | {p['equivalent']} | {p['of']} | "
                     f"{p['caught']} | {c['ill-formed']} | {c['unbounded']} | {c['timeout']} | "
                     f"{c['tlc-failed']} | {c['survived']} | {pct(p['pct'])} |")
        L.append('')
        lax = sc['caught'] + sc['classes']['ill-formed'] + sc['classes']['unbounded']
        L.append(f"Not the score: with ill-formed and unbounded counted as caught, {lax} of "
                 f"{sc['of']}.")
        L.append('')
    L.append('## The sites and the ablation')
    L.append('')
    L.append('Each guard and update dropped alone. A site is a rule only if a property then fails.')
    L.append('')
    L.append('| site | line | kind | text | tag | drop | caught by, or the check |')
    L.append('|---|---|---|---|---|---|---|')
    for s in data['sites']:
        if s['tag'] == 'env':
            res, h = 'env: not mutated', ''
        elif s['tag'] == 'later':
            res = f"later: {s['slice']}; tag " + ('accepted' if s['tag_ok'] else '**refused**')
            h = f"drop {s['ablation']['cls']}: {how(s['ablation'])}"
        else:
            a = s['ablation']
            res = ('**rule**' if s.get('rule') else f"**unfinished: {a['cls']}**"
                   if a['cls'] in UNFINISHED else a['cls'])
            h = how(a)
        L.append(f"| {s['id']} | {s['line']} | {s['kind']} | `{cell(s['text'])}` | {s['tag']} | "
                 f"{res} | {cell(h)} |")
    L.append('')
    if sc:
        L.append('## The mutants of the rules')
        L.append('')
        L.append('| mutant | kind | line | change | class | caught by, or the check |')
        L.append('|---|---|---|---|---|---|')
        for m in data['mutants']:
            L.append(f"| {m['id']} | {m['kind']} | {m['line']} | {cell(m['desc'])} | {m['cls']} | "
                     f"{cell(how(m))} |")
        L.append('')
    if data.get('notes'):
        L.append('## Text the tool did not read as a site')
        L.append('')
        for n in data['notes']:
            L.append(f"- {cell(n['text'])}")
        L.append('')
    with open(os.path.join(out, 'mutants.md'), 'w') as f:
        f.write('\n'.join(L))

# ---------------------------------------------------------------------------
# The self test
# ---------------------------------------------------------------------------

def norm(s):
    return ' '.join(s.split())


def note_key(n):
    """A note as (line, kind)."""
    return (n['line'], n['kind'])


class Counter:
    """Counts the TLC runs a block makes."""

    def __enter__(self):
        self.n, self.orig = 0, Tlc.run
        counter = self

        def run(tlc, *a, **k):
            counter.n += 1
            return counter.orig(tlc, *a, **k)
        Tlc.run = run
        return self

    def __exit__(self, *exc):
        Tlc.run = self.orig


def stopped(fn, *a):
    """fn's result, or the text it stopped with."""
    try:
        return fn(*a), None
    except SystemExit as e:
        return None, str(e.code)


def run_args(model, cfgs, root, limit, **kw):
    a = argparse.Namespace(model=model, cfg=cfgs, out=os.path.join(root, 'out'),
                           work=os.path.join(root, 'work'), limit=limit, workers=1, cap=10.0,
                           resume=False, name=None)
    for k, v in kw.items():
        setattr(a, k, v)
    return a


def check_run(want, folder, root, limit, bad, full=True):
    """Run the tool on a model of the self test and hold what it found to
    the model's expected.json. Returns the run's arguments and its data."""
    name = want['model'][:-4]
    a = run_args(os.path.join(folder, want['model']), [os.path.join(folder, b) for b in want['bounds']],
                 root, want.get('limit', limit))
    res, err = stopped(go, a, full)
    if err:
        bad.append(f'{name}: the run stopped: {err}')
        return a, None
    data, line, _ = res
    got_sites = {(s['line'], norm(s['text'])): s for s in data['sites']}
    for w in want['sites']:
        s = got_sites.pop((w['line'], norm(w['text'])), None)
        if s is None:
            bad.append(f"{name}: no site at line {w['line']}: {w['text']}")
            continue
        if s['kind'] != w['kind']:
            bad.append(f"{name}: line {w['line']}: kind {s['kind']}, want {w['kind']}")
        abl = s.get('ablation') or {}
        if s['tag'] == 'later':
            res = 'frame-dead'
            if s['slice'] != w.get('slice'):
                bad.append(f"{name}: line {w['line']}: slice {s['slice']}, want {w.get('slice')}")
            if abl.get('cls') != w.get('ablation'):
                bad.append(f"{name}: line {w['line']}: its later drop {abl.get('cls')}, want {w.get('ablation')}")
            tag = {True: 'accepted', False: 'refused'}.get(s.get('tag_ok'))
            if tag != w.get('tag'):
                bad.append(f"{name}: line {w['line']}: its later tag {tag}, want {w.get('tag')}")
        else:
            res = 'rule' if s.get('rule') else abl.get('cls')
        if res != w['result']:
            bad.append(f"{name}: line {w['line']} ({w['text']}): {res}, want {w['result']}")
        elif res == 'rule' and abl.get('by') != w['by']:
            bad.append(f"{name}: line {w['line']}: caught by {abl.get('by')}, want {w['by']}")
        elif 'at' in w and abl.get('at') != w['at']:
            bad.append(f"{name}: line {w['line']}: {res} at {abl.get('at')}, want {w['at']}")
    for (ln, t), s in got_sites.items():
        if s['tag'] != 'env':
            bad.append(f'{name}: a site not in expected.json: line {ln}: {t}')
    if 'env' in want:
        env = sorted(s['line'] for s in data['sites'] if s['tag'] == 'env')
        if env != want['env']:
            bad.append(f"{name}: env lines {env}, want {want['env']}")
    if 'notes' in want:
        notes = sorted(note_key(n) for n in data.get('notes', []))
        if notes != sorted(tuple(n) for n in want['notes']):
            bad.append(f"{name}: notes {notes}, want {want['notes']}")
    if full:
        got = {(m['line'], m['kind'], m['change']): m for m in data['mutants']}
        for w in want['mutants']:
            m = got.pop((w['line'], w['kind'], w.get('change', '')), None)
            if m is None:
                bad.append(f"{name}: no {w['kind']} mutant at line {w['line']} {w.get('change', '')}")
                continue
            if m['cls'] != w['result']:
                bad.append(f"{name}: {m['id']} ({m['desc']}): {m['cls']}, want {w['result']}")
            elif 'by' in w and m.get('by') != w['by']:
                bad.append(f"{name}: {m['id']}: caught by {m.get('by')}, want {w['by']}")
            elif 'at' in w and m.get('at') != w['at']:
                bad.append(f"{name}: {m['id']}: {m['cls']} at {m.get('at')}, want {w['at']}")
        for k, m in got.items():
            bad.append(f"{name}: a mutant not in expected.json: {m['id']} {m['desc']}")
        sc = data['score']
        for k, v in want['final'].items():
            if sc[k] != v:
                bad.append(f'{name}: {k} {sc[k]}, want {v}')
    if line != want['final_line']:
        bad.append(f"{name}: the last line is\n  {line}\nwant\n  {want['final_line']}")
    return a, data


def check_resume(want, final_line, folder, a, bad):
    """--resume on the run just made: nothing changed runs no TLC; each
    change of an input is refused, and the refusal names it."""
    a.resume = True
    with Counter() as c:
        res, err = stopped(go, a, True)
    if err:
        bad.append(f'resume with nothing changed stopped: {err}')
    else:
        if c.n != want['same_runs']:
            bad.append(f"resume with nothing changed ran TLC {c.n} times, want {want['same_runs']}")
        if res[1] != final_line:
            bad.append(f'resume with nothing changed ended\n  {res[1]}\nwant\n  {final_line}')
    jar = os.environ['TLA_JAR']
    scratch = os.path.join(os.path.dirname(a.out), 'changed')
    os.makedirs(scratch, exist_ok=True)
    for w in want['changes']:
        undo = []
        ch = w['change']
        if ch in ('cfg', 'model'):
            p = os.path.join(folder, 'small.cfg' if ch == 'cfg' else 'Props.tla')
            old = open(p).read()
            open(p, 'a').write('\n\\* a change\n')
            undo.append(lambda p=p, old=old: open(p, 'w').write(old))
        elif ch == 'file':
            p = os.path.join(folder, 'Extra.tla')
            open(p, 'w').write('---- MODULE Extra ----\n====\n')
            undo.append(lambda p=p: os.remove(p))
        elif ch in ('limit', 'cap', 'workers'):
            key = ch
            old = getattr(a, key)
            setattr(a, key, {'limit': old + 1, 'cap': 11.0, 'workers': 2}[key])
            undo.append(lambda key=key, old=old: setattr(a, key, old))
        elif ch == 'java':
            old = os.environ.get('JAVA_MEM')
            os.environ['JAVA_MEM'] = '-Xmx1g'
            undo.append(lambda old=old: os.environ.pop('JAVA_MEM') if old is None
                        else os.environ.__setitem__('JAVA_MEM', old))
        elif ch == 'jar':
            p = os.path.join(scratch, 'tla2tools.jar')
            shutil.copy(jar, p)
            open(p, 'ab').write(b'\0')
            os.environ['TLA_JAR'] = p
            undo.append(lambda: os.environ.__setitem__('TLA_JAR', jar))
        elif ch == 'tool':
            p = os.path.join(scratch, 'mutants.py')
            open(p, 'w').write(open(TOOL).read() + '\n# a change\n')
            old = TOOL
            globals()['TOOL'] = p
            undo.append(lambda old=old: globals().__setitem__('TOOL', old))
        try:
            with Counter() as c:
                res, err = stopped(go, a, True)
        finally:
            for u in undo:
                u()
        if err is None:
            bad.append(f"resume after a change of {ch} ({w['how']}) was not refused; it ran TLC {c.n} times")
        elif w['names'] not in err:
            bad.append(f"resume after a change of {ch} was refused, but its words do not name {w['names']}: {err}")
    a.resume = False


def check_tlc(st, bad):
    """classify on TLC's own lines, against tlc.json."""
    want = json.load(open(os.path.join(st, 'tlc.json')))
    for w in want['cases']:
        out = '\n'.join(w['out']) + '\n'
        try:
            r = classify(out, w.get('cap'), w['code'])
            verdict = r['verdict']
        except SystemExit:
            r, verdict = {}, 'stop'
        except Exception as e:
            r, verdict = {}, f'an error ({type(e).__name__}: {e})'
        if verdict != w['verdict']:
            bad.append(f"tlc.json, {w['why']}: {verdict}, want {w['verdict']}")
        elif 'prop' in w and r.get('prop') != w['prop']:
            bad.append(f"tlc.json, {w['why']}: property {r.get('prop')!r}, want {w['prop']!r}")
    say(f"tlc: {len(want['cases'])} of TLC's outputs read")


def check_score(bad):
    """The score's own sums, on a fixed list where each class appears."""
    t = score([('caught', 'drop-guard'), ('caught', 'flip'), ('ill-formed', 'flip'),
               ('unbounded', 'flip'), ('timeout', 'swap'), ('tlc-failed', 'flip'),
               ('survived', 'flip'), ('equivalent', 'flip'), ('frame-dead', 'drop-update')])
    got_t = (t['made'], t['equivalent'], t['frame_dead'], t['caught'], t['of'], t['ok'])
    if got_t != (9, 1, 1, 2, 7, False):
        bad.append(f'score on the fixed list: made, equivalent, frame-dead, caught, of, ok = {got_t}, '
                   'want (9, 1, 1, 2, 7, False)')
    t = score([('caught', 'drop-guard')] * 17 + [('ill-formed', 'flip')] * 3)
    if not (t['pct'] == 85.0 and t['ok']):
        bad.append(f"17 of 20 is {t['pct']} %, ok {t['ok']}: want 85.0 %, ok")


def check_squeeze(st, tmp, limit, bad):
    """The ablation under squeeze.py: a JVM that cannot start, TLC out of
    memory and a run past the limit leave the ablation unfinished."""
    folder = os.path.join(st, 'squeeze')
    want = json.load(open(os.path.join(folder, 'expected.json')))
    old = {k: os.environ.get(k) for k in ('HEAVY', 'SQUEEZE')}
    os.environ['HEAVY'] = f"{sys.executable} -I {os.path.join(st, 'squeeze.py')}"
    os.environ['SQUEEZE'] = ' '.join(f'{k}={v}' for k, v in want['squeeze'].items())
    try:
        check_run(want, folder, os.path.join(tmp, 'squeeze'), limit, bad, full=False)
    finally:
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def selftest(args):
    st = os.path.join(HERE, 'selftest')
    tmp = os.path.join(HERE, 'target', 'selftest')
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    bad = []
    check_tlc(st, bad)
    check_score(bad)
    check_marks(st, tmp, bad)
    # the toy, from its own folder
    want = json.load(open(os.path.join(st, 'expected.json')))
    check_run(want, st, os.path.join(tmp, 'toy'), args.limit, bad)
    # the second toy, from a copy, so that the resume check may change it
    src = os.path.join(tmp, 'props', 'src')
    shutil.copytree(os.path.join(st, 'props'), src)
    want = json.load(open(os.path.join(src, 'expected.json')))
    a, data = check_run(want, src, os.path.join(tmp, 'props'), args.limit, bad)
    if data:
        check_resume(want['resume'], want['final_line'], src, a, bad)
    check_squeeze(st, tmp, args.limit, bad)
    for b in bad:
        say('FAIL ' + b)
    if bad:
        say(f'FAIL mutants selftest: {len(bad)} difference{"" if len(bad) == 1 else "s"} from the answers')
        return 1
    say('ok mutants selftest')
    return 0


def parses(d, module, text):
    """TLC reads the text up to the constants: no parse or semantic error."""
    with open(os.path.join(d, module + '.tla'), 'w') as f:
        f.write(text)
    with open(os.path.join(d, module + '.cfg'), 'w') as f:
        f.write('INIT Init\nNEXT Next\n')
    out = subprocess.run(['java'] + os.environ.get('JAVA_MEM', '-Xmx2g').split() +
                         ['-XX:+UseParallelGC', '-cp', os.environ['TLA_JAR'], 'tlc2.TLC',
                          '-workers', '1', '-metadir', os.path.join(d, 'meta'), module + '.tla'],
                         cwd=d, capture_output=True, text=True).stdout
    shutil.rmtree(os.path.join(d, 'meta'), ignore_errors=True)
    return 'is not assigned a value' in out


def check_marks(st, tmp, bad):
    """The reading check: Marks.tla's sites, notes and would-be mutants
    against marks.json, every one of those mutants must parse, and each
    tag put where marks.json says must be refused."""
    want = json.load(open(os.path.join(st, 'marks.json')))
    m, err = stopped(Model, os.path.join(st, want['model']))
    if err:
        bad.append(f'Marks.tla: the reading stopped: {err}')
        return
    got = sorted((s['line'], s['kind'], norm(s['text']), s['tag'], s['slice']) for s in m.sites)
    exp = sorted((w['line'], w['kind'], norm(w['text']), w['tag'], w.get('slice'))
                 for w in want['sites'])
    for x in exp:
        if x not in got:
            bad.append(f'Marks.tla: no site {x}')
    for x in got:
        if x not in exp:
            bad.append(f'Marks.tla: a site not in marks.json: {x}')
    notes = sorted(note_key(n) for n in m.notes)
    exp_notes = sorted(tuple(n) for n in want['notes'])
    for x in exp_notes:
        if x not in notes:
            bad.append(f'Marks.tla: no note {x}')
    for x in notes:
        if x not in exp_notes:
            bad.append(f'Marks.tla: a note not in marks.json: {x}')
    muts = m.all_mutants()
    got = sorted((x['line'], x['kind'], x['change'], norm(t), x['later']) for x, t in muts)
    exp = sorted((w['line'], w['kind'], w.get('change', ''), norm(w['text']), w.get('later'))
                 for w in want['mutants'])
    for x in exp:
        if x not in got:
            bad.append(f'Marks.tla: no mutant {x}')
    for x in got:
        if x not in exp:
            bad.append(f'Marks.tla: a mutant not in marks.json: {x}')
    lines = m.text.split('\n')
    for w in want['refuse']:
        p = os.path.join(tmp, 'refuse', want['model'])
        os.makedirs(os.path.dirname(p), exist_ok=True)
        t = list(lines)
        t[w['line'] - 1] += '   ' + w['tag']
        open(p, 'w').write('\n'.join(t))
        _, err = stopped(Model, p)
        if err is None:
            bad.append(f"Marks.tla: the tag {w['tag']} on line {w['line']} was not refused")
        elif f":{w['line']}:" not in err:
            bad.append(f"Marks.tla: the tag {w['tag']} on line {w['line']} was refused, "
                       f"but its words do not name the line: {err}")
    d = os.path.join(tmp, 'parse')
    os.makedirs(d, exist_ok=True)
    if not parses(d, m.module, m.text):
        bad.append('Marks.tla itself does not parse')
        return
    for x, _ in muts:
        if not parses(d, m.module, m.apply(x['edits'])):
            bad.append(f"Marks.tla: mutant {x['id']} does not parse: {x['desc']}")
    say(f'marks: {len(m.sites)} sites, {len(muts)} mutants read and parsed')

# ---------------------------------------------------------------------------

def sites_cmd(args):
    model = Model(args.model)
    for s in model.sites:
        tag = {'live': '', 'env': '  [env: not mutated]', 'later': f"  [later: {s['slice']}]"}[s['tag']]
        n = (len(model.mutants_of(s)) + sum(1 for w in model.swaps if s['id'] in w['sites'])
             if s['tag'] != 'env' else 0)
        say(f"{s['id']} {s['kind']:6} line {s['line']:4}: {s['text']}{tag}"
            + (f'  ({n - 1} more mutants if a rule)' if n > 1 else ''))
    for n in model.notes:
        say('note: ' + n['text'])
    live = [s for s in model.sites if s['tag'] == 'live']
    later = [s for s in model.sites if s['tag'] == 'later']
    lat = {s['id'] for s in later}
    fd = (sum(len(model.mutants_of(s)) for s in later)
          + sum(1 for w in model.swaps if set(w['sites']) <= lat))
    say(f"ok sites {args.name or model.module}: {len(live)} sites to ablate "
        f"({sum(1 for s in live if s['kind'] == 'guard')} guards, "
        f"{sum(1 for s in live if s['kind'] == 'update')} updates), "
        f"{sum(1 for s in model.sites if s['tag'] == 'env')} env, {len(later)} later "
        f"({fd} frame-dead mutants), {len(model.notes)} notes")


def main():
    ap = argparse.ArgumentParser(description='Score a TLA+ model\'s one-rule mutants (V5-62).')
    ap.add_argument('command', nargs='?', choices=['sites', 'ablate', 'run'])
    ap.add_argument('model', nargs='?')
    ap.add_argument('--cfg', action='append', default=[])
    ap.add_argument('--out')
    ap.add_argument('--work')
    ap.add_argument('--limit', type=int, default=3600)
    ap.add_argument('--workers', type=int, default=1)
    ap.add_argument('--cap', type=float, default=10.0)
    ap.add_argument('--resume', action='store_true')
    ap.add_argument('--name')
    ap.add_argument('--selftest', action='store_true')
    args = ap.parse_args()
    if args.selftest:
        sys.exit(selftest(args))
    if not args.command or not args.model:
        ap.error('give a command and a model, or --selftest')
    if args.command == 'sites':
        sites_cmd(args)
        return
    _, _, ok = go(args, args.command == 'run')
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
