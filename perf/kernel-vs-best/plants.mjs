// The mistakes `calls.mjs`, `run.sh` and the bench's own checks are there to
// catch, planted one at a time in a copy of the bench, for PK1, PK3, PK4,
// PK6 and PK8 (crates/kernel/DESIGN.md 5.6).
//
// It copies what the bench builds from (the root manifest and toolchain
// file, crates/kernel, wire and rule, probes/p4-perf/best and this folder,
// as the working tree holds them) into a new folder of the system's
// temporary space, which it removes at the end. There it builds the bench
// with no plant, where `calls.mjs` must end `ok calls` and the bench must
// pass both its checks, the store frame's and PK1's, and end `ok
// kernel-vs-best`, or `FAIL kernel-vs-best` with PK1's lines the only ones
// that fail: since step B9a PK1 reads the whole step, which is past its bar
// until the cuts, and that is a finding, not a broken bench. Since step B10
// PK2, PK1's frame at 10,000 rows against the same bar, is past it too, a
// finding of its own, so its lines may fail beside PK1's. Then it builds
// each plant below, where `calls.mjs` must end `FAIL calls`, or, for a
// plant the call shape cannot show, the bench must stop at the check of
// the frame the plant is in, the store frame's or PK1's, before any round
// of that frame is timed. A plant that moves a part of PK1's step out of
// its clock, or counts one twice, must be stopped by the clock check
// itself, by name, not by some other failure. For the plant on the
// kernel's own place, `run.sh` must stop before the bench starts, so no
// kept run is made from a bench whose forms are called unlike. That copy is
// made a git checkout with its plant committed and one new file the commit
// does not hold, so `run.sh` must also stamp the run `with changes not
// committed`. Each copy runs its own `calls.mjs` and `run.sh`, so a change
// to either is tested.
//
// Since step B10's review three more plants sit in the frames of PK3, PK4
// and PK6, one each, and each must be stopped by its own frame's check, by
// that check's words, after the frame is made and before its check line or
// any of its rounds: PK3's field write aimed at a field best does not
// write, PK4's kernel follower applying nothing, and PK6's late batches
// never applied. Since the check of B10's fix round a second sits in PK6's
// frame: its lag taken away, so the late side commits at once. PK2's frame is PK1's code and check at fewer rows, and
// PK5 is read in PK1's frame, so PK1's plants stand for them.
//
// Run it after a change to `calls.mjs`, to `run.sh`, to the bench's forms
// or either place form, to a frame or its check, or to the toolchain. A plant whose text no longer
// matches fails by name: change the plant with the code. It ends
// `ok plants` or `FAIL plants`. It needs git, cargo, node, nm and objdump,
// and takes a few minutes.
//
// Usage: node perf/kernel-vs-best/plants.mjs

import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { cwd: here, encoding: 'utf8' }).trim();
const FROM = [
  'Cargo.toml',
  'Cargo.lock',
  'rust-toolchain.toml',
  'crates/kernel',
  'crates/wire',
  'crates/rule',
  'probes/p4-perf/best',
  'perf/kernel-vs-best',
];
const BYTES = 'perf/kernel-vs-best/bytes/src/lib.rs';
const MAIN = 'perf/kernel-vs-best/src/main.rs';
const STEP = 'perf/kernel-vs-best/src/step.rs';
const BENCH = 'kernel-vs-best';
const PLACE = 'crates/kernel/src/place.rs';
const CHUNKS = 'crates/kernel/src/chunks.rs';
// What the clock check's stop says, which a clock plant's stop must say.
const CLOCK = 'the clock check: ';

// Each plant: what it breaks, and its edits as [file, text, new text]. A
// text given as words must be in the file exactly once; one given as a
// pattern, at least once.
const PLANTS = [
  {
    name: 'the byte form with no #[inline] marks, as before step B3\'s review',
    edits: [[BYTES, /^\s*#\[inline\]\n/gm, '']],
  },
  {
    name: 'the twin of set_applied a call, with the kernel\'s set_applied made a function outside the timed loop',
    edits: [
      [BYTES, '    #[inline]\n    pub fn set_applied(', '    pub fn set_applied('],
      [
        MAIN,
        'fn main() -> ExitCode {\n',
        'fn main() -> ExitCode {\n    black_box(kernel::Place::set_applied as fn(&mut kernel::Place, Version, bool));\n',
      ],
    ],
  },
  {
    name: 'the kernel\'s Chunks::place marked #[inline]',
    edits: [[CHUNKS, '    pub fn place(', '    #[inline]\n    pub fn place(']],
  },
  {
    name: 'the kernel\'s Place::word kept a call',
    edits: [[PLACE, '    pub fn word(', '    #[inline(never)]\n    pub fn word(']],
    runSh: true,
  },
  {
    name: 'the cold form run on the store of words, as before step B3\'s review',
    edits: [[MAIN, 'Form::Cold => cold_round(st.cold, a),', 'Form::Cold => cold_round(st.words, a),']],
    check: true,
  },
  {
    name: 'the kernel\'s asks with no version guard, as before step B9a',
    edits: [
      [STEP, 'n: u32, guard: Version, field: bool) {', 'n: u32, _guard: Version, field: bool) {'],
      [STEP, 'Guard::Version(guard),', 'Guard::None,'],
    ],
    stepCheck: true,
  },
  {
    name: 'best\'s take left out, as before step B9a',
    edits: [
      [STEP, 'let n = self.st.take(&mut self.dst).expect("a step\'s notices fit");', 'let n = usize::from(self.st.noticed > 0);'],
    ],
    stepCheck: true,
  },
  {
    name: 'the kernel\'s take left out',
    edits: [
      [
        STEP,
        '        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n        let t7 = Instant::now();\n' +
          '        self.g.step(&mut self.c, Input::Take, &mut self.fx);\n',
        '        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n        let t7 = Instant::now();\n',
      ],
    ],
    stepCheck: true,
  },
  {
    name: 'the kernel\'s apply run outside its clock, after the caller hears its answers',
    edits: [
      [
        STEP,
        '        let t6 = Instant::now();\n        let e = Entry { index: self.index, term: 1, data: &self.buffer };\n' +
          '        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n',
        '        let e = Entry { index: self.index, term: 1, data: &self.buffer };\n' +
          '        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n        let t6 = Instant::now();\n',
      ],
    ],
    stepCheck: true,
    reason: CLOCK,
  },
  {
    name: 'best\'s apply run outside its clock',
    edits: [
      [STEP, '        self.st.end_batch();\n        let t4 = Instant::now();\n', '        self.st.end_batch();\n'],
      [
        STEP,
        '        let t3 = Instant::now();\n        self.st.begin_batch();\n',
        '        let t3 = Instant::now();\n        let t4 = Instant::now();\n        self.st.begin_batch();\n',
      ],
    ],
    stepCheck: true,
    reason: CLOCK,
  },
  {
    name: 'the kernel\'s ask read counted twice, its judge clocked from the ask read\'s start',
    edits: [[STEP, 'let parts = [(t0, t1), (t1, t2), (t2, t3), (t3, t4), (t4, t5),', 'let parts = [(t0, t1), (t0, t2), (t2, t3), (t3, t4), (t4, t5),']],
    stepCheck: true,
    reason: CLOCK,
  },
  {
    name: 'best\'s ask read counted twice, its judge clocked from the ask read\'s start',
    edits: [[STEP, 'let parts = [(t0, t1), (t1, t2), (t2, t3), (t3, t4), (t5, t6)];', 'let parts = [(t0, t1), (t0, t2), (t2, t3), (t3, t4), (t5, t6)];']],
    stepCheck: true,
    reason: CLOCK,
  },
  {
    name: 'PK3\'s kernel asks writing a field best does not, `m` for `n`',
    edits: [[STEP, '            &[Step::Text("n")]\n', '            &[Step::Text("m")]\n']],
    frame: { pin: 'PK3', check: 'PK3 step check: ', round: 'PK3 step round ', reason: 'the kernel with 1 writers and best differ' },
  },
  {
    name: 'PK4\'s kernel follower applying none of its leader\'s batches',
    edits: [
      [
        STEP,
        '        let e = Entry { index: l.index, term: 1, data: &l.buffer };\n' +
          '        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n',
        '        let _e = Entry { index: l.index, term: 1, data: &l.buffer };\n',
      ],
    ],
    frame: { pin: 'PK4', check: 'PK4 check: ', round: 'PK4 round ', reason: 'the kernel holds the row' },
  },
  {
    name: 'PK6\'s batches committed late and never applied',
    edits: [
      [
        STEP,
        '            self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);\n        }\n        let t7 = Instant::now();\n',
        '            let _ = e;\n        }\n        let t7 = Instant::now();\n',
      ],
    ],
    frame: { pin: 'PK6', check: 'PK6 check: ', round: 'PK6 round ', reason: 'a notice an ask taken' },
  },
  {
    name: 'PK6\'s lag taken away, a lag of one batch, which is the commit at once',
    edits: [[STEP, 'const LAG: usize = 4;', 'const LAG: usize = 1;']],
    frame: { pin: 'PK6', check: 'PK6 check: ', round: 'PK6 round ', reason: 'the lag is not there' },
  },
];

const tmp = mkdtempSync(join(tmpdir(), 'kernel-vs-best-plants-'));
const target = join(tmp, 'target');
const env = { ...process.env, CARGO_TARGET_DIR: target };
let ok = true;

function say(line) {
  console.log(line);
}

function copy() {
  const tree = join(tmp, 'tree');
  rmSync(tree, { recursive: true, force: true });
  const files = execFileSync('git', ['ls-files', '-z', '-co', '--exclude-standard', '--', ...FROM], {
    cwd: root,
    encoding: 'utf8',
  })
    .split('\0')
    .filter((f) => f && !f.startsWith('perf/kernel-vs-best/results/'));
  execFileSync('mkdir', ['-p', tree]);
  // tar keeps each file's time, so cargo rebuilds only what a plant changes.
  const tar = spawnSync('sh', ['-c', `tar --null -T - -cf - | tar -xf - -C "${tree}"`], {
    cwd: root,
    input: files.join('\0'),
  });
  if (tar.status !== 0) throw new Error(`the copy failed: ${tar.stderr}`);
  return tree;
}

function plant(tree, [file, text, next]) {
  const path = join(tree, file);
  const was = readFileSync(path, 'utf8');
  const n = typeof text === 'string' ? was.split(text).length - 1 : (was.match(text) ?? []).length;
  if (typeof text === 'string' ? n !== 1 : n === 0) {
    return `its text is in ${file} ${n} times, not ${typeof text === 'string' ? 'once' : 'at least once'}`;
  }
  writeFileSync(path, was.replace(text, next));
  return null;
}

function build(tree) {
  const r = spawnSync('cargo', ['build', '-q', '--release', '--manifest-path', join(tree, 'perf/kernel-vs-best/Cargo.toml')], {
    cwd: join(tree, 'perf/kernel-vs-best'),
    env,
    encoding: 'utf8',
  });
  return r.status === 0 ? null : (r.stderr || r.stdout).trim().split('\n').slice(-3).join(' / ');
}

// Makes the copy a git checkout of its own, with all it holds committed,
// and then adds a file the commit does not hold, in the kernel's folder.
function checkout(tree) {
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=plants', '-c', 'user.email=plants@localhost', '-c', 'commit.gpgsign=false', ...args], {
      cwd: tree,
      stdio: 'ignore',
    });
  git('init', '-q');
  git('add', '-A');
  git('commit', '-q', '--no-verify', '-m', 'plant');
  writeFileSync(join(tree, 'crates/kernel/new-since-commit.txt'), 'not committed\n');
}

// Runs the built bench to its end: its lines, what it said on stderr, and
// its exit.
function bench() {
  const r = spawnSync(join(target, 'release', BENCH), [], { env, encoding: 'utf8', timeout: 600_000 });
  const out = (r.stdout ?? '').trim().split('\n');
  return { status: r.status, out, err: r.stderr ?? '', last: out[out.length - 1] };
}

function calls(tree) {
  const r = spawnSync('node', [join(tree, 'perf/kernel-vs-best/calls.mjs')], { env, encoding: 'utf8' });
  const lines = r.stdout.trim().split('\n');
  return { status: r.status, last: lines[lines.length - 1], fails: lines.filter((l) => l.startsWith('FAIL ') && !l.startsWith('FAIL calls')) };
}

try {
  let tree = copy();
  let why = build(tree);
  if (why) {
    say(`FAIL plants: the bench does not build with no plant: ${why}`);
    process.exit(1);
  }
  const clean = calls(tree);
  if (clean.status === 0 && clean.last.startsWith('ok calls')) say(`ok no plant: ${clean.last}`);
  else {
    ok = false;
    say(`FAIL no plant: calls.mjs should pass and says: ${clean.last}`);
  }
  const run = bench();
  const checked = run.out.some((l) => l.startsWith('check: ')) && run.out.some((l) => l.startsWith('step check: '));
  const failed = run.out.filter((l) => l.startsWith('FAIL ') && !l.startsWith('FAIL kernel-vs-best'));
  if (checked && run.status === 0 && run.last.startsWith('ok kernel-vs-best')) {
    say(`ok no plant: the bench passes both checks and ends ${run.last}`);
  } else if (
    checked &&
    run.status === 1 &&
    run.last.startsWith('FAIL kernel-vs-best') &&
    failed.length > 0 &&
    failed.every((l) => l.startsWith('FAIL PK1 at ') || l.startsWith('FAIL PK2 at '))
  ) {
    say(`ok no plant: the bench passes both checks and ends FAIL on PK1 and PK2 alone, a finding: ${failed.join('; ')}`);
  } else {
    ok = false;
    say(
      `FAIL no plant: the bench should pass both checks and end ok, or FAIL on PK1 and PK2 alone (exit ${run.status}; ` +
        `last line: ${run.last}; lines that fail: ${failed.join('; ') || 'none'})`,
    );
  }
  for (const p of PLANTS) {
    tree = copy();
    why = p.edits.map((e) => plant(tree, e)).find((w) => w);
    if (why) {
      ok = false;
      say(`FAIL plant "${p.name}" no longer applies: ${why}`);
      continue;
    }
    why = build(tree);
    if (why) {
      ok = false;
      say(`FAIL plant "${p.name}" does not build: ${why}`);
      continue;
    }
    if (p.check) {
      const r = bench();
      if (r.status !== 0 && !r.out.some((l) => l.startsWith('check: ') || l.startsWith('round '))) {
        say(`caught by the bench's check "${p.name}": it stops before any round is timed (exit ${r.status})`);
      } else {
        ok = false;
        say(`FAIL plant "${p.name}": the bench's check passes it (exit ${r.status}; last line: ${r.last})`);
      }
      continue;
    }
    if (p.frame) {
      // Caught by its own frame's check: the frame was made, and the bench
      // stops, by the check's words, before that frame's check line or any
      // of its rounds.
      const f = p.frame;
      const r = bench();
      const made = r.out.some((l) => l.startsWith(`${f.pin} frame: `));
      const stopped = r.status !== 0 && made && !r.out.some((l) => l.startsWith(f.check) || l.startsWith(f.round));
      if (stopped && r.err.includes(f.reason)) {
        say(`caught by ${f.pin}'s check "${p.name}": it stops before any round of ${f.pin}'s frame is timed (exit ${r.status}, saying "${f.reason}")`);
      } else {
        ok = false;
        say(
          `FAIL plant "${p.name}": ${f.pin}'s check does not stop it by saying "${f.reason}" (exit ${r.status}; ` +
            `frame made: ${made}; last line: ${r.last}; stderr: ${r.err.trim().split('\n').slice(-2).join(' / ')})`,
        );
      }
      continue;
    }
    if (p.stepCheck) {
      const r = bench();
      const stopped = r.status !== 0 && !r.out.some((l) => l.startsWith('step check: ') || l.startsWith('step round '));
      if (stopped && p.reason && !r.err.includes(p.reason)) {
        ok = false;
        say(`FAIL plant "${p.name}": the bench stops, but not by saying "${p.reason.trim()}" (exit ${r.status}; stderr: ${r.err.trim().split('\n').slice(-2).join(' / ')})`);
      } else if (stopped) {
        say(`caught by PK1's check "${p.name}": it stops before any round of PK1's frame is timed (exit ${r.status}${p.reason ? `, saying "${p.reason.trim()}"` : ''})`);
      } else {
        ok = false;
        say(`FAIL plant "${p.name}": PK1's check passes it (exit ${r.status}; last line: ${r.last})`);
      }
      continue;
    }
    const c = calls(tree);
    if (c.status === 0) {
      ok = false;
      say(`FAIL plant "${p.name}": calls.mjs passes it: ${c.last}`);
      continue;
    }
    say(`caught "${p.name}": ${c.fails.join('; ') || c.last}`);
    if (p.runSh) {
      checkout(tree);
      const r = spawnSync('sh', [join(tree, 'perf/kernel-vs-best/run.sh')], { env, encoding: 'utf8', timeout: 600_000 });
      const out = (r.stdout ?? '').trim().split('\n');
      const stopped = r.status !== 0 && out.some((l) => l.startsWith('FAIL calls')) && !out.some((l) => l.startsWith('start '));
      if (stopped) say(`caught by run.sh "${p.name}": it stops before the bench starts, with ${out[out.length - 1]}`);
      else {
        ok = false;
        say(`FAIL plant "${p.name}": run.sh does not stop before the bench (exit ${r.status}; last line: ${out[out.length - 1]})`);
      }
      if (out[0].endsWith(', with changes not committed')) say(`stamped by run.sh: a file new since the commit gives "${out[0]}"`);
      else {
        ok = false;
        say(`FAIL stamp: run.sh does not mark a file new since the commit; its first line is "${out[0]}"`);
      }
    }
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
if (ok) say(`ok plants: ${PLANTS.length} of ${PLANTS.length} caught, the bench with no plant passes both checks, and run.sh marks a file not committed`);
else {
  say('FAIL plants');
  process.exit(1);
}
