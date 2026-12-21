// SKETCH, throwaway: turns capture.ts's JSON into the data file the studio page reads, in the
// app's own terms: each request a client made (a call of a method, or a write), what it wrote,
// what the kitchen function did with it, each error with its line in the app's code, each row's
// history, the replays of two changes, and the servers kept to one corner.
//
// Times are milliseconds on the capture's one clock (0 = the capture's start, `app.began` in
// epoch ms). A server's own times (its tape's) move onto that clock by the median gap between a
// client's send and the ask's arrival on that server life; a life no client write reached is
// aligned by the times it applied the same entries as a life already aligned.
//
//   node sketches/studio/prepare.mjs <capture.json> <out.json>
import fs from 'node:fs'
import path from 'node:path'

const [src, out] = process.argv.slice(2)
const d = JSON.parse(fs.readFileSync(src, 'utf8'))
const here = path.dirname(new URL(import.meta.url).pathname)
const r1 = (x) => Math.round(x * 10) / 10
const median = (xs) => { const a = [...xs].sort((x, y) => x - y); return a[Math.floor(a.length / 2)] }
const big = (v) => BigInt(v)
const byVersion = (a, b) => (big(a.version) < big(b.version) ? -1 : big(a.version) > big(b.version) ? 1 : 0)
const fail = (why) => { console.error(`prepare: ${why}`); process.exit(1) }

// ---- The app's code ----
const files = { 'orders.ts': fs.readFileSync(path.join(here, 'app/orders.ts'), 'utf8') }
const lines = files['orders.ts'].split('\n')
const lineOf = (re) => lines.findIndex((l) => re.test(l)) + 1
const fns = [
  { name: 'place', kind: 'method', res: 'orders', file: 'orders.ts', from: lineOf(/^\s+place:/), to: lineOf(/^\s+place:/) + 7, about: 'Checks the cart, adds up the total and writes the order.' },
  { name: 'pay', kind: 'method', res: 'orders', file: 'orders.ts', from: lineOf(/^\s+pay:/), to: lineOf(/^\s+pay:/) + 4, about: 'Marks the order paid and keeps the card\'s last digits.' },
  { name: 'cancel', kind: 'method', res: 'orders', file: 'orders.ts', from: lineOf(/^\s+cancel:/), to: lineOf(/^\s+cancel:/) + 4, about: 'Staff cancel an order, with a reason.' },
  { name: 'kitchen', kind: 'derive', res: 'orders', into: 'kitchen', file: 'orders.ts', from: lineOf(/^export const kitchen/), to: lineOf(/^export const kitchen/) + 9, about: 'Turns each change of an order into the kitchen\'s ticket for it.' },
]
const clients = [
  { id: 'web-checkout-1', label: 'Web checkout 1', about: 'customers placing and paying for orders' },
  { id: 'web-checkout-2', label: 'Web checkout 2', about: 'customers placing and paying for orders, guests too' },
  { id: 'staff-tablet', label: 'Staff tablet', about: 'notes, pickup times and cancels' },
  { id: 'kitchen-screen', label: 'Kitchen screen', about: 'shows tickets, marks them ready' },
]

// ---- The log, by row ----
const USER = new Set(['orders', 'kitchen'])
const rowOf = (key) => { const [res, rest] = [key.slice(0, key.indexOf('/')), key.slice(key.indexOf('/') + 1)]; const dot = rest.indexOf('.'); return dot < 0 ? { res, row: rest, path: [] } : { res, row: rest.slice(0, dot), path: rest.slice(dot + 1).split('.') } }
const entries = d.log.filter((e) => USER.has(e.name) && (e.what === 'write' || e.what === 'call taken'))
const byRow = new Map()
for (const e of entries) {
  const { res, row, path: p } = rowOf(e.key)
  e.res = res; e.row = row; e.path = p
  const k = `${res}/${row}`
  if (!byRow.has(k)) byRow.set(k, [])
  byRow.get(k).push(e)
}
for (const xs of byRow.values()) xs.sort(byVersion)
const system = {}
for (const e of d.log) {
  if (USER.has(e.name) && e.what !== 'mark') continue
  const k = e.what === 'mark' ? 'deriver marks' : e.name.startsWith('#') ? e.name : 'deriver home'
  system[k] = (system[k] ?? 0) + 1
}

// ---- The run's clock: each server life's offset ----
const s1 = (h) => h[1] + 1
const life = (h) => `${s1(h)}/${h[2]}`
const opsByEntry = new Map()
for (const o of d.ops) if (o.kind === 'write' && o.code === 'done') opsByEntry.set(`${o.resource ?? 'orders'}/${o.key}${o.path ? '.' + o.path.join('.') : ''}@${o.answer.version}`, o)
const gaps = new Map()
const push = (m, k, x) => { if (!m.has(k)) m.set(k, []); m.get(k).push(x) }
for (const e of entries) {
  const o = opsByEntry.get(`${e.key}@${e.version}`)
  if (o === undefined || o.ms > 20) continue
  const h = e.hops.find((x) => /^the ask arrives on link \d+ \(a client's\): ask \d+, copy 0/.test(x[4]))
  if (h !== undefined) push(gaps, life(h), o.t - h[3])
}
const offset = new Map([...gaps].map(([k, xs]) => [k, median(xs)]))
for (let round = 0; round < 3; round++) {
  const more = new Map()
  for (const e of entries) {
    const folds = e.hops.filter((h) => /^(folded: applied|committed: a commit fact)/.test(h[4]) && h[3] !== null)
    const known = folds.filter((h) => offset.has(life(h)))
    if (known.length === 0) continue
    const ref = Math.min(...known.map((h) => h[3] + offset.get(life(h))))
    for (const h of folds) if (!offset.has(life(h))) push(more, life(h), ref - h[3])
  }
  for (const [k, xs] of more) offset.set(k, median(xs))
}
const off = (h) => offset.get(life(h)) ?? fail(`no clock for server life ${life(h)}`)
console.log('clock offsets', Object.fromEntries([...offset].map(([k, v]) => [k, r1(v)])))

// ---- Requests: each op a client made ----
const ops = [...d.ops].sort((a, b) => a.t - b.t)
const reqs = ops.map((o, i) => {
  const r = { i: i + 1, c: o.c, t: r1(o.t), ms: o.ms, kind: o.kind, res: o.resource ?? 'orders', key: o.key }
  if (o.kind === 'call') { r.m = o.m; r.arg = o.arg } else { r.path = o.path; r.value = o.value }
  r.code = o.code
  if (o.code === 'done') r.answer = o.kind === 'call' ? o.answer : undefined
  else r.reason = o.reason ?? null
  r.w = []
  r.caused = []
  return r
})

// Each call's writes, as the replay of the code that ran saw them.
const recorded = d.changes.find((c) => c.id === 'recorded')
const sig = (key, arg) => `${key}|${JSON.stringify(arg)}`
const recOf = new Map()
for (const x of recorded.rows) push(recOf, sig(x.path[0], x.arg), x)
const parseWrite = (s) => {
  const eq = s.indexOf(' = ')
  const left = s.slice(0, eq)
  const dot = left.indexOf('.')
  return { row: dot < 0 ? left : left.slice(0, dot), path: dot < 0 ? [] : left.slice(dot + 1).split('.'), value: JSON.parse(s.slice(eq + 3)) }
}
let notRecorded = 0
for (const r of reqs) {
  if (r.kind !== 'call') continue
  const x = recOf.get(sig(r.key, r.arg))?.shift()
  if (x === undefined) { r.unrec = true; notRecorded++; continue }
  r.rec = { s: x.s + 1, l: x.l, link: x.link, ask: x.ask }
  r.w = x.was.writes.map(parseWrite).map((w) => ({ path: w.path, value: w.value }))
}

// Join each request to its row's log: per row, calls taken in order to the row's calls in send
// order, each call's own writes after it; client writes by their answered version.
const callsOfRow = new Map()
for (const r of reqs) if (r.kind === 'call') push(callsOfRow, `${r.res}/${r.key}`, r)
const reqOfEntry = new Map()
for (const [k, xs] of byRow) {
  const calls = callsOfRow.get(k) ?? []
  let ci = -1
  let wi = 0
  for (const e of xs) {
    if (e.what === 'call taken') { ci++; wi = 0; const r = calls[ci]; if (r === undefined) fail(`${k}: a call taken with no call`); r.v = e.version; r.n = e.n; reqOfEntry.set(e.n, r); continue }
    if (opsByEntry.has(`${e.key}@${e.version}`)) continue // a client's write (its arrival maybe cut by the crash)
    if (e.who === '-' && e.res === 'orders') {
      const r = calls[ci]
      if (r === undefined) fail(`${k}: a method write before any call`)
      const w = r.w[wi++]
      if (w !== undefined) { if (w.path.join('.') !== e.path.join('.')) fail(`${k}: write ${e.key} is not ${w.path.join('.')}`); w.v = e.version; w.n = e.n }
      else if (!r.unrec) fail(`${k}: more writes than the call made`)
      else r.w.push({ path: e.path, value: null, v: e.version, n: e.n, unknown: true })
      reqOfEntry.set(e.n, r)
    }
  }
  if (ci + 1 !== calls.length) fail(`${k}: ${calls.length} calls, ${ci + 1} taken`)
}
const reqByWrite = new Map()
for (const r of reqs) {
  if (r.kind !== 'write' || r.code !== 'done') continue
  const o = ops[r.i - 1]
  const e = (byRow.get(`${r.res}/${r.key}`) ?? []).find((x) => x.version === o.answer.version)
  if (e === undefined) fail(`write ${r.i} not in the log`)
  r.v = e.version; r.n = e.n
  r.w = [{ path: r.path, value: r.value, v: e.version, n: e.n }]
  reqOfEntry.set(e.n, r)
  reqByWrite.set(`${r.res}/${r.key}@${e.version}`, r)
}
const reqOfVersion = new Map()
for (const r of reqs) for (const w of r.w) if (w.v !== undefined) reqOfVersion.set(`${r.res}/${r.key}@${w.v}`, { r, w })

// When each write was saved on each server (first fold there), on the run's clock.
const entryOf = new Map(entries.map((e) => [e.n, e]))
const savedOf = (n) => {
  const e = entryOf.get(n)
  const at = {}
  for (const h of e.hops) {
    if (!/^folded: applied/.test(h[4]) || h[3] === null) continue
    const s = s1(h)
    const t = h[3] + off(h)
    if (at[s] === undefined || t < at[s]) at[s] = r1(t)
  }
  return at
}
for (const r of reqs) for (const w of r.w) if (w.n !== undefined) w.saved = savedOf(w.n)

// ---- The kitchen function's writes ----
const seen = new Map()
for (const x of d.derived) {
  const k = `${x.op}|${JSON.stringify(x.key)}|${x.from}|${x.version}`
  const y = seen.get(k)
  if (y === undefined || x.at < y.at) seen.set(k, x)
}
const derived = [...seen.values()].sort((a, b) => a.at - b.at).map((x, i) => {
  const src = reqOfVersion.get(`orders/${x.from}@${x.version}`)
  if (src === undefined) fail(`kitchen write from ${x.from}@${x.version} has no request`)
  const o = { i: i + 1, t: r1(x.at), op: x.op, key: x.key[0], path: x.key.slice(1), value: x.value, from: x.from, srcV: x.version, req: src.r.i, srcPath: src.w.path }
  src.r.caused.push(o.i)
  src.w.caused = o.i
  return o
})
const kitchenSets = new Map()
for (const x of derived) push(kitchenSets, `kitchen/${x.key}`, x)
for (const [k, xs] of byRow) {
  if (!k.startsWith('kitchen/')) continue
  const mine = xs.filter((e) => e.who.startsWith('deriver'))
  const ds = (kitchenSets.get(k) ?? []).sort((a, b) => (big(a.srcV) < big(b.srcV) ? -1 : 1))
  if (mine.length !== ds.length) fail(`${k}: ${mine.length} deriver writes in the log, ${ds.length} printed`)
  mine.forEach((e, j) => { ds[j].v = e.version; ds[j].n = e.n; ds[j].saved = savedOf(e.n) })
}
// What the kitchen function did with each change of an order: a ticket write, or nothing.
const skipped = {}
for (const r of reqs) {
  if (r.res !== 'orders') continue
  for (const w of r.w) {
    if (w.v === undefined || w.caused !== undefined) continue
    const what = w.path.length === 0 ? 'whole order' : w.path[0] === 'status' ? `status = ${JSON.stringify(w.value)}` : w.path.join('.')
    skipped[what] = (skipped[what] ?? 0) + 1
  }
}

// ---- Errors: the app's frames from each thrown call ----
const errOf = new Map()
for (const e of d.errs) push(errOf, sig(e.method, e.arg), e)
const frames = (stack) => stack.split('\n').slice(1).map((l) => /at (?:async )?(\S+) \((?:file:\/\/)?(.*):(\d+):(\d+)\)/.exec(l)).filter((m) => m !== null).map((m) => ({ fn: m[1], file: m[2], line: +m[3], col: +m[4] }))
for (const r of reqs) {
  if (r.code !== 'threw') continue
  const e = errOf.get(sig(r.m, r.arg))?.shift()
  if (e === undefined) fail(`no error printed for request ${r.i}`)
  const fs_ = frames(e.stack)
  const app = fs_.filter((f) => f.file.includes('/app/')).map((f) => ({ ...f, file: path.basename(f.file) }))
  r.err = { type: e.name, message: e.message, frames: app, hidden: fs_.length - app.length, s: e.s }
}

// ---- Rows: each row's history, and its value at the end ----
const final = d.rows.find((x) => x.s === 1).rows
const set = (obj, p, v) => {
  if (p.length === 0) return structuredClone(v)
  const o = obj === undefined || obj === null || typeof obj !== 'object' ? {} : structuredClone(obj)
  let cur = o
  for (let k = 0; k < p.length - 1; k++) { if (cur[p[k]] === null || typeof cur[p[k]] !== 'object') cur[p[k]] = {}; cur = cur[p[k]] }
  cur[p[p.length - 1]] = structuredClone(v)
  return o
}
// A call whose record the crash cut (it ran on the server that was killed, just before): its
// writes are in the log, but the replay has not their values. Read them from the committed rows
// the servers printed as they changed: the row's first change after the call was sent.
const at = (obj, p) => p.reduce((o, k) => (o === undefined || o === null ? undefined : o[k]), obj)
const seenOf = new Map()
for (const x of d.seen ?? []) push(seenOf, `${x.res}/${x.key}`, x)
for (const xs of seenOf.values()) xs.sort((a, b) => a.at - b.at)
for (const r of reqs) {
  if (!r.unrec) continue
  for (const w of r.w) {
    const firsts = [1, 2, 3].map((s) => (seenOf.get(`${r.res}/${r.key}`) ?? []).find((x) => x.s === s && x.at >= r.t)).filter((x) => x !== undefined)
    const vals = new Set(firsts.map((x) => JSON.stringify(at(x.value, w.path))))
    if (firsts.length === 0 || vals.size !== 1) fail(`request ${r.i}: no single committed value for ${w.path.join('.')} (${[...vals].join(' | ')})`)
    w.value = at(firsts[0].value, w.path)
    delete w.unknown
  }
}
const history = { orders: {}, kitchen: {} }
for (const r of reqs) {
  for (const w of r.w) {
    if (w.v === undefined) continue
    ;(history[r.res][r.key] ??= []).push({ v: w.v, t: r1(Math.min(...Object.values(w.saved ?? {}), r.t + r.ms)), path: w.path, value: w.value, req: r.i, ...(w.fromEnd ? { fromEnd: true } : {}) })
  }
  if (r.kind === 'write' && r.code !== 'done') (history[r.res][r.key] ??= []).push({ v: null, t: r1(r.t), path: r.path, value: r.value, req: r.i, refused: r.code })
}
for (const x of derived) (history.kitchen[x.key] ??= []).push({ v: x.v, t: r1(Math.min(...Object.values(x.saved ?? {}), x.t)), path: x.path, value: x.value, kitchen: x.i, op: x.op })
const check = { orders: 0, kitchen: 0 }
for (const res of ['orders', 'kitchen']) {
  for (const [key, hs] of Object.entries(history[res])) {
    hs.sort((a, b) => (a.v === null || b.v === null ? a.t - b.t : big(a.v) < big(b.v) ? -1 : 1))
    let val
    for (const h of hs) {
      if (h.refused) { h.before = val === undefined ? null : structuredClone(val); continue }
      if (h.op === 'remove') val = undefined
      else val = set(val, h.path, h.value)
    }
    if (JSON.stringify(val) !== JSON.stringify(final[res][key])) { console.log('differs', res, key, JSON.stringify(val), JSON.stringify(final[res][key])); continue }
    check[res]++
  }
  if (Object.keys(final[res]).length !== Object.keys(history[res]).filter((k) => final[res][k] !== undefined || history[res][k].some((h) => !h.refused)).length) console.log(`rows ${res}: ${Object.keys(final[res]).length} at the end, ${Object.keys(history[res]).length} with a history`)
}
console.log('rows rebuilt from history and equal to the servers\'', check)
for (const r of reqs) if (r.kind === 'write' && r.code !== 'done') {
  const h = history[r.res][r.key].find((x) => x.req === r.i)
  r.before = h.before
}
for (const s of [2, 3]) {
  const other = d.rows.find((x) => x.s === s)?.rows
  if (other !== undefined && JSON.stringify(other) !== JSON.stringify(final)) console.log(`server ${s}'s rows differ from server 1's`)
}

// ---- The servers: lives, leaders, the stop ----
const kill = d.events.find((e) => e.kind === 'kill')
const restart = d.events.find((e) => e.kind === 'start' && e.t > kill.t)
const end = Math.max(...d.events.map((e) => e.t))
const groups = ['orders/0', 'orders/1', 'kitchen/0', 'kitchen/1']
const leaders = {}
for (const g of groups) {
  const [gn, gi] = g.split('/')
  const segs = []
  let cur = null
  for (const h of d.health) {
    const x = h.groups.find((y) => y[0] === gn && y[1] === +gi)
    if (x === undefined || x[2] !== 'leads') continue
    if (cur === null || cur.s !== h.s || cur.term !== x[3]) { if (cur !== null) segs.push(cur); cur = { s: h.s, term: x[3], from: h.t, to: h.t } } else cur.to = h.t
  }
  if (cur !== null) segs.push(cur)
  for (const seg of segs) {
    if (seg.s === kill.s && seg.to < kill.t + 400 && seg.to > kill.t - 400) seg.to = kill.t
    if (seg.from > kill.t) {
      let first = Infinity
      for (const e of entries) {
        if (e.name !== gn || e.group !== +gi) continue
        for (const h of e.hops) if (/^judged and sealed in a batch/.test(h[4]) && s1(h) === seg.s && h[3] + off(h) > kill.t && h[3] + off(h) < first) first = h[3] + off(h)
      }
      if (first < Infinity) seg.from = r1(first)
    }
  }
  segs[0].from = Math.min(segs[0].from, 400)
  segs[segs.length - 1].to = end
  leaders[g] = segs.map((x) => ({ from: x.from, to: x.to, s: x.s, term: x.term }))
}
const gapsAfterKill = groups.map((g) => {
  const segs = leaders[g]
  const k = segs.findIndex((x) => x.to === kill.t)
  return k < 0 || segs[k + 1] === undefined ? null : { g, from: kill.t, to: segs[k + 1].from }
}).filter((x) => x !== null)
const replay = new Map(d.replay.lines.map((l) => { const m = /^server (\d+) life (\d+): (\w+) \((\d+) inputs/.exec(l); return [`${+m[1] + 1}/${m[2]}`, { verdict: m[3], inputs: +m[4] }] }))
const lives = []
for (const s of [1, 2, 3]) {
  const starts = d.events.filter((e) => e.s === s && e.kind === 'start')
  starts.forEach((st, k) => {
    const next = starts[k + 1]?.t ?? Infinity
    const within = (kind) => d.events.find((e) => e.s === s && e.kind === kind && e.t > st.t && e.t < next)
    const tape = d.trace.tapes.find((x) => x.s + 1 === s && x.l === k + 1)
    const rp = replay.get(`${s}/${k + 1}`)
    lives.push({ s, l: k + 1, start: st.t, up: within('up')?.t ?? null, open: within('open')?.t ?? null, end: within('exit')?.t ?? end, how: within('kill') !== undefined ? 'crash' : 'stopped', tape: tape?.bytes ?? 0, inputs: rp?.inputs ?? 0, same: rp?.verdict === 'same' })
  })
}
// Caught up: the restarted life's last apply of an entry committed before it started.
const back = lives.find((x) => x.s === kill.s && x.l === 2)
let caught = 0
let behind = 0
for (const e of entries) {
  const commits = e.hops.filter((h) => /^committed: a commit fact/.test(h[4]) && !(s1(h) === back.s && h[2] === 2)).map((h) => h[3] + off(h))
  if (!(Math.min(...commits) < back.start)) continue
  const f = e.hops.find((h) => /^folded: applied/.test(h[4]) && s1(h) === back.s && h[2] === 2)
  if (f === undefined) continue
  behind++
  caught = Math.max(caught, f[3] + off(f))
}
back.caught = r1(caught)
back.behind = behind
const health = d.health.map((h) => ({ t: h.t, s: h.s, cpu: h.cpu, mb: Math.round(h.rss / 1048576) }))
const lost = entries.filter((e) => /lost with a tape's end/.test(e.outcome)).length

// ---- Changes: the replays, by request ----
const recIndex = new Map()
for (const r of reqs) if (r.rec !== undefined) recIndex.set(`${r.rec.s}/${r.rec.l}/${r.rec.link}/${r.rec.ask}`, r.i)
const lineDiff = (a, b) => {
  const A = a.split('\n'); const B = b.split('\n')
  const L = Array.from({ length: A.length + 1 }, () => new Array(B.length + 1).fill(0))
  for (let i = A.length - 1; i >= 0; i--) for (let j = B.length - 1; j >= 0; j--) L[i][j] = A[i] === B[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1])
  const outp = []
  let i = 0; let j = 0
  while (i < A.length || j < B.length) {
    if (i < A.length && j < B.length && A[i] === B[j]) { outp.push([' ', A[i], i + 1, j + 1]); i++; j++ } else if (j < B.length && (i === A.length || L[i][j + 1] >= L[i + 1][j])) { outp.push(['+', B[j], null, j + 1]); j++ } else { outp.push(['-', A[i], i + 1, null]); i++ }
  }
  return outp
}
const changes = d.changes.filter((c) => c.id !== 'recorded').map((c) => {
  files[c.file] = c.source
  const rows = []
  for (const x of c.rows) {
    if (x.differs === null) continue
    const req = recIndex.get(`${x.s + 1}/${x.l}/${x.link}/${x.ask}`)
    if (req === undefined) fail(`${c.id}: a replayed call with no request`)
    rows.push({ req, was: x.was.end, now: x.now.end, writes: x.now.writes.map(parseWrite).map((w) => ({ path: w.path, value: w.value })), moved: x.moved })
  }
  return { id: c.id, title: c.title, file: c.file, ms: c.ms, calls: c.calls, same: c.calls - rows.length, rows, diff: lineDiff(files['orders.ts'], c.source) }
})

// ---- Self-checks ----
const n = (f) => reqs.filter(f).length
const okAll = reqs.filter((r) => r.code === 'done')
for (const r of okAll) if (r.v === undefined) fail(`request ${r.i} (${r.code}) has no place in the log`)
console.log(`requests ${reqs.length}: done ${okAll.length}, threw ${n((r) => r.code === 'threw')}, refused ${n((r) => r.code !== 'done' && r.code !== 'threw')}; not in the recording ${notRecorded}; kitchen writes ${derived.length}; skipped`, skipped)

const data = {
  app: { name: 'Bramble', project: d.project, began: d.began, took: r1(d.took), servers: 3 },
  files, fns, clients, reqs, derived, rows: final, history,
  changes,
  cluster: {
    kill: { s: kill.s, t: kill.t }, restart: { t: restart.t }, end, lives, leaders, gaps: gapsAfterKill, health,
    system, lost, notRecorded,
    clientsFrom: d.events.find((e) => e.kind === 'client').t, clientsTo: d.events.find((e) => e.text === 'clients told to stop').t,
  },
}
fs.mkdirSync(path.dirname(out), { recursive: true })
fs.writeFileSync(out, JSON.stringify(data))
console.log(`wrote ${out}: ${(fs.statSync(out).size / 1e6).toFixed(2)} MB`)
