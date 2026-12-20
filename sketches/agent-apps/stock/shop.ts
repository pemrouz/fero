// The shop: runs a file of actions, one JSON line each, and writes each action's answer.
//
//   node shop.ts <actions.jsonl> <answers.jsonl> [<pace ms>]
//
// Actions:
//   { "op": "seed", "item": "apple", "stock": 12 }               the item's start stock
//   { "op": "order", "order": "o7", "item": "apple", "qty": 3 }  an order: accepted or refused
// Answers (one line per action, in order):
//   { "op": "seed", "item": "apple", "ok": true }
//   { "op": "order", "order": "o7", "ok": true, "stock": 9 }  or  { ..., "ok": false, "why": "out of stock" }
// It runs the actions one at a time, so the answers do not depend on timing. It prints
// `answered <k>` as it goes and `shop done <k>` at the end. Type `dump <file>` to have items,
// low and jobs, as this client reads them live, written to the file as JSON. Ctrl-C stops it.
import fs from 'node:fs'
import readline from 'node:readline'
import { fero, FeroError } from '../../../server/index.ts'
import { HOSTS, PROJECT } from './shared.ts'

const [actionsFile, answersFile, paceArg] = process.argv.slice(2)
if (actionsFile === undefined || answersFile === undefined) {
  console.error('usage: node shop.ts <actions.jsonl> <answers.jsonl> [<pace ms>]')
  process.exit(2)
}
const pace = Number(paceArg ?? 20)
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => { link?.close(); process.exit(0) })

link = await fero.connect(PROJECT)
const items = await fero('items', { hosts: HOSTS })
const low = await fero('low', { hosts: HOSTS })
const jobs = await fero('jobs', { hosts: HOSTS })

// Live pictures, for `dump`.
const view: Record<string, Record<string, unknown>> = { items: {}, low: {}, jobs: {} }
for (const [name, r] of [['items', items], ['low', low], ['jobs', jobs]] as const) {
  ;(r.data as any).connect((rows: Record<string, unknown>) => { view[name] = rows })
}
readline.createInterface({ input: process.stdin }).on('line', (line) => {
  // `dump <file>`: the state into the file (fero.spawn echoes every child line, so not to stdout).
  const m = /^dump (.+)$/.exec(line.trim())
  if (m === null) return
  fs.writeFileSync(m[1] as string, JSON.stringify(view))
  console.log(`dumped ${m[1]}`)
})

/** Runs `f`, again on an answer that may or may not have committed (both actions are safe to repeat). */
const again = async <T>(what: string, f: () => Promise<T>): Promise<T> => {
  for (let tries = 1; ; tries++) {
    try {
      return await f()
    } catch (e) {
      const code = e instanceof FeroError ? e.code : String(e)
      if (code === 'threw' || tries >= 10) throw e
      console.log(`retry ${what} after ${code}`)
      await sleep(300)
    }
  }
}

const out = fs.openSync(answersFile, 'w')
const actions = fs.readFileSync(actionsFile, 'utf8').split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l))
let k = 0
for (const a of actions) {
  let answer: Record<string, unknown>
  if (a.op === 'seed') {
    await again(`seed ${a.item}`, () => items.set([a.item], { stock: a.stock, taken: {}, last: '' }))
    answer = { op: 'seed', item: a.item, ok: true }
  } else if (a.op === 'order') {
    const r = await again(`order ${a.order}`, () => (items.data as any)[a.item].order({ order: a.order, qty: a.qty })) as Record<string, unknown>
    if (r.again === true) console.log(`order ${a.order} was taken before its answer came`)
    answer = r.ok === true ? { op: 'order', order: a.order, ok: true, stock: r.stock } : { op: 'order', order: a.order, ok: false, why: r.why }
  } else {
    answer = { op: a.op, ok: false, why: 'unknown action' }
  }
  fs.writeSync(out, JSON.stringify(answer) + '\n')
  k++
  if (k % 10 === 0) console.log(`answered ${k}`)
  if (pace > 0) await sleep(pace)
}
fs.closeSync(out)
console.log(`shop done ${k}`)
