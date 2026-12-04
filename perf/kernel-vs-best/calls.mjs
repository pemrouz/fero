// The call shape of the bench's two place forms, for PK8
// (crates/kernel/DESIGN.md 5.6).
//
// PK8 times places in words (the kernel's `Place`) against places in bytes
// (`bytes/`, the crate `place-bytes`). The bench calls each form across a
// crate line. With no link-time optimisation the compiler still inlines
// some small functions across that line on its own, and leaves others as
// calls. If it inlines a function of one form and leaves its twin in the
// other form a call, the second form pays calls the first does not, and
// PK8 reads wrong.
//
// So this reads the calls each form makes in its timed loop, in the built
// bench's machine code, and checks that the two forms make the same ones.
// Each form's round is a function of its own that is never inlined
// (`words_round` and `bytes_round` in src/main.rs). From each, it counts
// every call into the bench's own code, which it follows (its steps and
// closures, and the kernel's generic code made for them, such as
// `Index::find` with the closure that compares a key), and every call into
// the twin types' methods (`Place` and `PlaceBytes`, `Chunks` and
// `ChunksBytes`, `Share` and `ShareBytes`) and the store parts both forms
// share (`Index`, `index::hash`, `Big`). Where the code reads a function's
// address and calls through it, that is a call too. Then, with each twin
// named as its partner, the two forms must make the same calls, each as
// many times, but `KeyWords::pack`, which only places in words need:
// packing a key into words is part of what PK8 times.
//
// What it cannot read fails, never passes: a call through an address it
// cannot trace back to a function, or a form's round that is missing.
// It ends `ok calls` or `FAIL calls`. `run.sh` runs it before every kept
// run and stops on a FAIL, and `plants.mjs` checks that it catches the
// mistakes it is for.
//
// It reads x86-64 code with GNU `objdump` and `nm`, as this box builds.
//
// Usage, after the bench is built:
//   node perf/kernel-vs-best/calls.mjs [the built bench]
// By default it reads target/release/kernel-vs-best under $CARGO_TARGET_DIR,
// or under this folder's target/.

import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const bin = process.argv[2] ?? join(process.env.CARGO_TARGET_DIR ?? join(here, 'target'), 'release', 'kernel-vs-best');

// Each form's timed round.
const ROUNDS = { words: 'kernel_vs_best::words_round', bytes: 'kernel_vs_best::bytes_round' };

// Each name of the words form, and its twin in the byte form. A name of
// the bench's own code differs between the forms only by its step.
const TWINS = [
  ['kernel::place::Place', 'place_bytes::PlaceBytes'],
  ['kernel::chunks::Chunks', 'place_bytes::ChunksBytes'],
  ['kernel::chunks::Share', 'place_bytes::ShareBytes'],
  ['kernel_vs_best::words_step', 'kernel_vs_best::bytes_step'],
];

// The calls that are read beside the bench's own code: a twin type's
// method, or a store part both forms share.
const READ = /^<?(kernel::place::Place|kernel::chunks::Chunks|kernel::chunks::Share|place_bytes::PlaceBytes|place_bytes::ChunksBytes|place_bytes::ShareBytes|kernel::index::Index|kernel::big::Big)>?::[a-z_0-9]+|^kernel::index::hash$|^<kernel::place::KeyWords>::pack$/;

// What only the words form calls, by design.
const WORDS_ONLY = new Set(['<kernel::place::KeyWords>::pack']);

function fail(why) {
  console.log(`FAIL calls: ${why}`);
  process.exit(1);
}

function run(cmd, args) {
  try {
    return execFileSync(cmd, args, { encoding: 'utf8', maxBuffer: 1 << 30 });
  } catch (e) {
    fail(`${cmd} could not read ${bin}: ${e.message.split('\n')[0]}`);
  }
}

if (!existsSync(bin)) fail(`no built bench at ${bin}; build it first`);

// Every function's start, with each name the linker gave it there.
const names = new Map();
for (const l of run('nm', ['-C', '--defined-only', bin]).split('\n')) {
  const m = /^([0-9a-f]+) [tTwW] (.+)$/.exec(l);
  if (!m) continue;
  const at = parseInt(m[1], 16);
  if (!names.has(at)) names.set(at, []);
  names.get(at).push(m[2]);
}
if (names.size === 0) fail(`no function names in ${bin}; is it stripped?`);

// The address table the code calls through: each slot and the function
// it holds, or the name of one in a shared library (`memcpy`), which is
// neither form's code.
const slots = new Map();
for (const l of run('objdump', ['-R', bin]).split('\n')) {
  const m = /^([0-9a-f]+) R_X86_64_RELATIVE\s+\*ABS\*\+0x([0-9a-f]+)$/.exec(l.trim());
  if (m) slots.set(parseInt(m[1], 16), parseInt(m[2], 16));
  const x = /^([0-9a-f]+) R_X86_64_(GLOB_DAT|JUMP_SLOT)\s+(\S+)$/.exec(l.trim());
  if (x) slots.set(parseInt(x[1], 16), x[3]);
}

// The machine code, function by function.
const fns = new Map();
{
  let cur = null;
  for (const l of run('objdump', ['-d', '-C', '--no-show-raw-insn', bin]).split('\n')) {
    const h = /^([0-9a-f]+) <(.+)>:$/.exec(l);
    if (h) {
      cur = { at: parseInt(h[1], 16), name: h[2], code: [] };
      fns.set(cur.at, cur);
      continue;
    }
    const i = /^\s+([0-9a-f]+):\s+(.*)$/.exec(l);
    if (i && cur) cur.code.push({ at: parseInt(i[1], 16), text: i[2].trim() });
  }
}
const starts = [...fns.keys()].sort((a, b) => a - b);
for (let k = 0; k < starts.length; k++) fns.get(starts[k]).end = starts[k + 1] ?? Infinity;

function start(name) {
  for (const [at, ns] of names) if (ns.includes(name)) return at;
  return undefined;
}

// The function an address names: a function's start, or a slot of the
// table that holds one; or, as its name, a shared library's.
function target(at) {
  if (fns.has(at)) return at;
  const s = slots.get(at);
  if (typeof s === 'string' || (s !== undefined && fns.has(s))) return s;
  return undefined;
}

const SUB = {
  rax: ['eax', 'ax', 'al'], rbx: ['ebx', 'bx', 'bl'], rcx: ['ecx', 'cx', 'cl'], rdx: ['edx', 'dx', 'dl'],
  rsi: ['esi', 'si', 'sil'], rdi: ['edi', 'di', 'dil'], rbp: ['ebp', 'bp', 'bpl'], rsp: ['esp', 'sp', 'spl'],
};
for (let n = 8; n <= 15; n++) SUB[`r${n}`] = [`r${n}d`, `r${n}w`, `r${n}b`];
const CALLER_SAVED = new Set(['rax', 'rcx', 'rdx', 'rsi', 'rdi', 'r8', 'r9', 'r10', 'r11']);
function full(reg) {
  for (const [r, subs] of Object.entries(SUB)) if (r === reg || subs.includes(reg)) return r;
  return reg;
}

// A call through a register: the function whose address the register
// holds, read back through the code before the call; or nothing.
function through(f, k, reg) {
  for (let j = k - 1; j >= 0; j--) {
    const t = f.code[j].text;
    if (/^call\b/.test(t)) {
      if (CALLER_SAVED.has(reg)) return undefined;
      continue;
    }
    const ops = /^\S+\s+(.*?)(?:\s+#.*)?$/.exec(t)?.[1] ?? '';
    const dst = /,%([a-z0-9]+)$/.exec(ops)?.[1] ?? /^%([a-z0-9]+)$/.exec(ops)?.[1];
    if (!dst || full(dst) !== reg) continue;
    const mov = /^mov\s+(\S+),%[a-z0-9]+(?:\s+#\s+([0-9a-f]+))?/.exec(t);
    if (mov && /\(%rip\)$/.test(mov[1]) && mov[2]) return target(parseInt(mov[2], 16));
    const copy = /^mov\s+%([a-z0-9]+),%[a-z0-9]+$/.exec(t);
    if (copy) return through(f, j, full(copy[1]));
    const lea = /^lea\s+\S+\(%rip\),%[a-z0-9]+\s+#\s+([0-9a-f]+)/.exec(t);
    if (lea) return target(parseInt(lea[1], 16));
    return undefined;
  }
  return undefined;
}

// The calls a form's round makes into the code that is read, by name,
// with how many times each is made; the bench's own code is followed.
function calls(root) {
  const at = start(root);
  if (at === undefined || !fns.has(at)) fail(`no ${root} in ${bin}: the bench must keep each form's round a function of its own`);
  const made = new Map();
  const seen = new Set([at]);
  const todo = [at];
  const own = (a) => (names.get(a) ?? [fns.get(a).name]).some((n) => n.includes('kernel_vs_best::'));
  while (todo.length) {
    const f = fns.get(todo.pop());
    // Each call, and each function address read that no call here uses.
    const called = [];
    const read = [];
    f.code.forEach((ins, k) => {
      const t = ins.text;
      const direct = /^(call|j[a-z]+)\s+([0-9a-f]+) </.exec(t);
      if (direct) {
        const a = parseInt(direct[2], 16);
        if (a >= f.at && a < f.end) return;
        const to = target(a);
        if (to === undefined) fail(`${f.name} jumps to ${direct[2]}, which starts no function`);
        called.push(to);
        return;
      }
      const note = /#\s+([0-9a-f]+)/.exec(t);
      const noted = note ? target(parseInt(note[1], 16)) : undefined;
      if (/^(call|jmp)\s+\*\S+\(%rip\)/.test(t)) {
        if (noted === undefined) fail(`${f.name} calls through a slot at ${ins.at.toString(16)} that holds no function`);
        called.push(noted);
        return;
      }
      const reg = /^call\s+\*%([a-z0-9]+)$/.exec(t);
      if (reg) {
        const to = through(f, k, full(reg[1]));
        if (to === undefined) {
          fail(`${f.name} calls through %${reg[1]} at ${ins.at.toString(16)}, and the address it holds cannot be read`);
        }
        called.push(to);
        return;
      }
      if (/^call\s+\*/.test(t)) {
        fail(`${f.name} calls through ${t.replace(/^call\s+/, '')} at ${ins.at.toString(16)}, a table this cannot read`);
      }
      if (noted !== undefined) read.push(noted);
    });
    const used = new Set(called);
    for (const to of [...called, ...read.filter((a) => !used.has(a))]) {
      if (typeof to === 'string') continue;
      const ns = (names.get(to) ?? [fns.get(to).name]).map(bare);
      const mine = own(to);
      if (mine && !seen.has(to)) {
        seen.add(to);
        todo.push(to);
      }
      const name = ns.find((n) => READ.test(n)) ?? (mine ? ns.find((n) => n.includes('kernel_vs_best::')) : undefined);
      if (name) made.set(name, (made.get(name) ?? 0) + 1);
    }
  }
  return made;
}

// A name without its generic arguments, which name the bench's closures,
// and with a closure of the bench named by its step alone.
function bare(n) {
  return unbracket(n).replace(/::\{closure#\d+\}/g, '::{closure}');
}
function unbracket(n) {
  let out = '';
  let depth = 0;
  for (let k = 0; k < n.length; k++) {
    if (n.startsWith('::<', k) && depth === 0 && out.length > 0 && !out.endsWith('<')) {
      depth = 1;
      k += 2;
      continue;
    }
    if (depth > 0) {
      if (n[k] === '<') depth++;
      else if (n[k] === '>') depth--;
      continue;
    }
    out += n[k];
  }
  return out;
}

// A name of the words form as its twin in the byte form, and back.
function partner(n) {
  for (const [w, b] of TWINS) if (n.includes(w)) return n.replace(w, b);
  return n;
}
function back(n) {
  for (const [w, b] of TWINS) if (n.includes(b)) return n.replace(b, w);
  return n;
}

const words = calls(ROUNDS.words);
const bytes = calls(ROUNDS.bytes);
const short = (n) => n.replace(/^<?(kernel::(place|chunks|index|big)::|place_bytes::|kernel_vs_best::)/, '').replace(/>::/, '::');
const list = (m) => [...m].sort().map(([n, c]) => `${short(n)} ${c}`).join(', ') || 'none';
console.log(`words: ${list(words)}`);
console.log(`bytes: ${list(bytes)}`);

let ok = true;
const asBytes = new Map();
for (const [n, c] of words) {
  if (WORDS_ONLY.has(n)) continue;
  asBytes.set(partner(n), c);
}
for (const n of new Set([...asBytes.keys(), ...bytes.keys()])) {
  const w = asBytes.get(n) ?? 0;
  const b = bytes.get(n) ?? 0;
  if (w === b) continue;
  ok = false;
  const twin = short(back(n));
  if (w === 0) console.log(`FAIL ${short(n)} is a call in the bytes round where ${twin} is inlined in the words round`);
  else if (b === 0) console.log(`FAIL ${short(n)} is inlined in the bytes round where ${twin} is a call in the words round`);
  else console.log(`FAIL ${twin} is called ${w} times in the words round, ${short(n)} ${b} times in the bytes round`);
}
if (!ok) fail('the two place forms are not called alike in their timed rounds, so PK8 does not compare like for like');
const total = [...bytes.values()].reduce((a, b) => a + b, 0);
console.log(`ok calls: the two place forms make the same ${total} call${total === 1 ? '' : 's'} in their timed rounds`);
