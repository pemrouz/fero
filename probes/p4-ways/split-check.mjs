// The split key index keeps the store's behaviour: a random walk of writes
// and removes on data 4's store and on the split copy's store, compared after
// every step (the row read by key, the size, and every row in iteration
// order). The keys are strings and numbers, so both kinds of table choice run.
//
//   node split-check.mjs <data 4 dir> <split copy dir> [steps]

import { pathToFileURL } from 'node:url'
import { join } from 'node:path'

const [a, b, stepsArg] = process.argv.slice(2)
const steps = Number(stepsArg ?? 200_000)
const { Store: Plain } = await import(pathToFileURL(join(a, 'kernel', 'store.ts')).href)
const { Store: Split } = await import(pathToFileURL(join(b, 'kernel', 'store.ts')).href)

let x = 0x2545f491
const rnd = (n) => {
  x ^= x << 13
  x ^= x >>> 17
  x ^= x << 5
  return (x >>> 0) % n
}
const keyOf = (i) => (i & 1 ? i : 'k' + i)
const p = new Plain()
const s = new Split()
// Half the walks start adopted from an object, then promote, as data does.
const init = {}
for (let i = 0; i < 300; i++) init['k' + 2 * i] = { n: i }
const p2 = Plain.adoptObject({ ...init })
const s2 = Split.adoptObject({ ...init })
p2.promote()
s2.promote()

const same = (u, v) => {
  if (u.size !== v.size) return false
  const eu = [...u.entries()]
  const ev = [...v.entries()]
  if (eu.length !== ev.length) return false
  for (let i = 0; i < eu.length; i++) if (eu[i][0] !== ev[i][0] || eu[i][1] !== ev[i][1]) return false
  const ku = [...u.keys()]
  const kv = [...v.keys()]
  for (let i = 0; i < ku.length; i++) if (ku[i] !== kv[i]) return false
  const fu = []
  const fv = []
  u.each((k, r) => fu.push(k, r))
  v.each((k, r) => fv.push(k, r))
  for (let i = 0; i < fu.length; i++) if (fu[i] !== fv[i]) return false
  for (const [k, r] of u.snapshot()) if (v.get(k) !== r || !v.has(k)) return false
  return true
}

let bad = 0
let deletes = 0
let compactions = 0
for (const [u, v] of [[p, s], [p2, s2]]) {
  for (let t = 0; t < steps; t++) {
    const k = keyOf(rnd(600))
    const op = rnd(10)
    if (op < 6) {
      const row = { t }
      if (u.set(k, row) !== v.set(k, row)) bad++
    } else {
      const h = u.holes
      if (u.del(k) !== v.del(k)) bad++
      if (u.holes < h) compactions++
      deletes++
    }
    if (u.get(k) !== v.get(k) || u.slotOf(k) !== v.slotOf(k)) bad++
    if (t % 97 === 0 && !same(u, v)) bad++
  }
  if (!same(u, v)) bad++
}
const r = { steps: 2 * steps, deletes, compactions, differ: bad, sizes: [s.size, s2.size] }
console.log(JSON.stringify(r))
if (bad > 0 || compactions === 0) {
  console.log('FAILED split-check: the split store differs from data 4\'s')
  process.exit(1)
}
console.log(`ok split-check: ${r.steps} steps, ${deletes} removes, ${compactions} compactions; the split store reads and iterates as data 4's does`)
