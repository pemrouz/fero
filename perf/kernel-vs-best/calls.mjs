// The call shape of the bench's two place forms, for PK8
// (crates/kernel/DESIGN.md 5.6).
//
// PK8 times places in words (the kernel's `Place`) against places in bytes
// (`bytes/`, the crate `place-bytes`). The bench calls each form across a
// crate line. With no link-time optimisation the compiler still inlines
// some small functions across that line on its own, and others it leaves
// as calls. If it inlines a function of one form and leaves its twin in the
// other form a call, the second form pays calls the first does not, and
// PK8 reads wrong.
//
// This reads the built bench's symbols with `nm` and checks the two forms
// alike: for each pair of twin types, the methods that are still functions
// of their own (calls, not inlined) must be the same in both. It ends
// `ok calls` or `FAIL calls`.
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

// Each type of the kernel's form, and its twin in the byte form.
const TWINS = [
  ['kernel::place::Place', 'place_bytes::PlaceBytes'],
  ['kernel::chunks::Chunks', 'place_bytes::ChunksBytes'],
  ['kernel::chunks::Share', 'place_bytes::ShareBytes'],
];

function fail(why) {
  console.log(`FAIL calls: ${why}`);
  process.exit(1);
}

if (!existsSync(bin)) fail(`no built bench at ${bin}; build it first`);
let out;
try {
  out = execFileSync('nm', ['-C', bin], { encoding: 'utf8', maxBuffer: 1 << 28 });
} catch (e) {
  fail(`nm could not read ${bin}: ${e.message}`);
}

// A method's own code: `<path::Type>::name` (or `path::Type::name`), a
// function symbol, text or weak.
const calls = new Map(TWINS.flat().map((t) => [t, new Set()]));
const line = /^[0-9a-f]+ [tTwW] <?([A-Za-z_0-9:]+?)>?::([a-z_0-9]+)$/;
for (const l of out.split('\n')) {
  const m = line.exec(l.trim());
  if (m && calls.has(m[1])) calls.get(m[1]).add(m[2]);
}

const seen = [...calls.values()].reduce((n, s) => n + s.size, 0);
if (seen === 0) fail(`no method of either form is in ${bin}'s symbols; is it stripped?`);

let ok = true;
for (const [words, bytes] of TWINS) {
  const w = calls.get(words);
  const b = calls.get(bytes);
  const name = (t) => t.split('::').pop();
  for (const m of [...w].filter((m) => !b.has(m)).sort()) {
    console.log(`FAIL ${name(bytes)}::${m} is inlined where ${name(words)}::${m} is a call`);
    ok = false;
  }
  for (const m of [...b].filter((m) => !w.has(m)).sort()) {
    console.log(`FAIL ${name(bytes)}::${m} is a call where ${name(words)}::${m} is inlined`);
    ok = false;
  }
  console.log(`${name(words)} and ${name(bytes)}: calls ${[...w].sort().join(', ') || 'none'}`);
}
if (!ok) fail('the two place forms are not called alike, so PK8 does not compare like for like');
console.log(`ok calls: the two place forms are called alike (${seen} methods read)`);
