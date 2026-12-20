// SKETCH, throwaway: turns capture.ts's JSON into the small data file the studio prototype
// reads (studio/data.json). Server numbers become the example's (1 to 3) everywhere; each
// hop's time moves from its server's own clock onto the run's one clock (the capture's),
// by the median gap between a client's send and its ask's arrival on that server life.
//
//   node sketches/studio/prepare.mjs <capture.json> <out.json>
import fs from 'node:fs'
import path from 'node:path'

const [src, out] = process.argv.slice(2)
const d = JSON.parse(fs.readFileSync(src, 'utf8'))
const USER = new Set(['orders', 'totals'])
const r1 = (x) => Math.round(x * 10) / 10

// ---- Hops: parsed from the debugger's words into parts ----
const parse = (h) => {
  const [step, s, l, t, what, pos, , cause] = h
  const S = s === null ? null : s + 1
  let m
  const o = { step, s: S, l, t, pos }
  if ((m = /^the ask arrives on link (\d+) \(a client's\): ask (\d+), copy (\d+)/.exec(what))) return { ...o, k: 'in', link: +m[1], ask: +m[2], copy: +m[3] }
  if ((m = /^the ask is forwarded on link (\d+) \(a member's\): ask (\d+), copy (\d+)/.exec(what))) return { ...o, k: 'fwd', link: +m[1], ask: +m[2], copy: +m[3], from: cause === null ? null : cause[0] + 1 }
  if ((m = /^the ask goes down in a hand-in: ask (\d+), copy (\d+)/.exec(what))) return { ...o, k: 'hand', ask: +m[1], copy: +m[2] }
  if ((m = /^judged and sealed in a batch of group (\d+), committed at index (\d+)/.exec(what))) return { ...o, k: 'seal', group: +m[1], index: +m[2] }
  if ((m = /^judged and sealed in a batch of group (\d+): no copy applied it/.exec(what))) return { ...o, k: 'seal-unused', group: +m[1] }
  if ((m = /^on the leader's disk: appended at index (\d+)/.exec(what))) return { ...o, k: 'disk', index: +m[1] }
  if ((m = /^committed: a commit fact at index (\d+)/.exec(what))) return { ...o, k: 'commit', index: +m[1] }
  if ((m = /^folded: applied at index (\d+)(?: \(and (\d+) more times)?/.exec(what))) return { ...o, k: 'fold', index: +m[1], again: m[2] === undefined ? 0 : +m[2] }
  if ((m = /^the leader answers the forward on link (\d+): (.*)$/.exec(what))) return { ...o, k: 'fans', link: +m[1], code: m[2] }
  if ((m = /^the answer: an ANSWER on link (\d+) to ask (\d+), (.*)$/.exec(what))) return { ...o, k: 'ans', link: +m[1], ask: +m[2], code: m[3] }
  if ((m = /^the answer: a kind 9 item on local link (\d+) to ask (\d+), (.*)$/.exec(what))) return { ...o, k: 'ans-local', ask: +m[2], code: m[3] }
  if ((m = /^a DELTA leaves on link (\d+), sub (\d+)/.exec(what))) return { ...o, k: 'delta', link: +m[1], sub: +m[2] }
  if ((m = /^a picture leaves on link (\d+), sub (\d+)/.exec(what))) return { ...o, k: 'picture', link: +m[1], sub: +m[2] }
  if ((m = /^(judged and sealed|on the leader's disk|the answer|committed and folded|the ask arrives): lost with the end of server (\d+) life (\d+)'s tape \((.*)\)$/.exec(what))) return { ...o, k: 'lost', stage: m[1], ls: +m[2] + 1, ll: +m[3], why: m[4] }
  if ((m = /^(judged and sealed|on the leader's disk|the answer|committed and folded|the ask arrives): none$/.exec(what))) return { ...o, k: 'none', stage: m[1] }
  if (/^the second client/.test(what)) return null
  return { ...o, k: 'note', text: what }
}

// A hop packed as an array: kind, server, life, time, then the kind's own parts.
const pack = (h) => {
  const x = [h.k, h.s, h.l, h.t]
  switch (h.k) {
    case 'in': return [...x, h.link, h.ask, h.copy]
    case 'fwd': return [...x, h.link, h.ask, h.copy, h.from]
    case 'hand': return [...x, h.ask, h.copy]
    case 'seal': return [...x, h.group, h.index]
    case 'disk': case 'commit': return [...x, h.index]
    case 'fold': return [...x, h.index, h.again]
    case 'fans': case 'ans': return [...x, h.link, h.code]
    case 'ans-local': return [...x, h.ask, h.code]
    case 'delta': case 'picture': return [...x, h.link, h.sub]
    case 'lost': return [...x, h.stage, h.ls, h.ll, h.why]
    case 'none': return [...x, h.stage]
    default: return [...x, h.text ?? '']
  }
}

// ---- The run's clock: each server life's offset ----
const sendOf = new Map(d.writes.map((w) => [`orders/order-${w.k}`, w]))
const gaps = new Map()
for (const e of d.log) {
  const w = sendOf.get(e.key)
  if (w === undefined || w.ms > 20) continue
  const first = e.hops.find((h) => h[4].startsWith('the ask arrives on link') && h[4].includes('copy 0'))
  if (first === undefined) continue
  const key = `${first[1] + 1}/${first[2]}`
  if (!gaps.has(key)) gaps.set(key, [])
  gaps.get(key).push((w.t - w.ms) - first[3])
}
const offset = new Map()
for (const [k, xs] of gaps) {
  xs.sort((a, b) => a - b)
  offset.set(k, xs[Math.floor(xs.length / 2)])
}
// A life no client write reached directly: take its server's other life's, else the mean.
// A life no client write reached directly (server 1 here): from the forwards it took, each against
// the direct copy it forwards on an aligned life.
const fgaps = new Map()
for (const e of d.log) {
  for (const h of e.hops) {
    if (!h[4].startsWith('the ask is forwarded') || h[7] === null) continue
    const me = `${h[1] + 1}/${h[2]}`
    const from = [...offset.keys()].find((k) => k.startsWith(`${h[7][0] + 1}/`))
    if (offset.has(me) || from === undefined) continue
    if (!fgaps.has(me)) fgaps.set(me, [])
    fgaps.get(me).push(h[7][1] + offset.get(from) - h[3])
  }
}
for (const [k, xs] of fgaps) {
  xs.sort((a, b) => a - b)
  offset.set(k, xs[Math.floor(xs.length / 2)])
}
const all = [...offset.values()]
const mean = all.reduce((a, b) => a + b, 0) / all.length
const off = (s, l) => offset.get(`${s}/${l}`) ?? offset.get(`${s}/1`) ?? mean
console.log('offsets', Object.fromEntries(offset))

// ---- The log: user resources in full, system ones counted ----
const system = {}
const log = []
const hops = {}
for (const e of d.log) {
  if (!USER.has(e.name) || e.what === 'mark') {
    const k = e.what === 'mark' ? `${e.name} marks` : e.name.startsWith('#') ? e.name : 'deriver home'
    system[k] = (system[k] ?? 0) + 1
    continue
  }
  const hs = e.hops.map(parse).filter((x) => x !== null).map((h) => (h.t === null ? h : { ...h, t: r1(h.t + off(h.s, h.l)) }))
  const who = e.who.replace(/server (\d+)/, (_, n) => `server ${+n + 1}`)
  log.push({ n: e.n, r: e.name, g: e.group, i: e.index, k: e.k, slot: e.slot, seq: e.seq, v: e.version, what: e.what, key: e.key.slice(e.name.length + 1), who, out: e.outcome, lost: e.lost === null ? null : { lives: e.lost.lives.map((x) => ({ s: x.s + 1, l: x.l })), why: e.lost.why } })
  hops[e.n] = hs
}

// ---- Leaders over time, from the first seal of each term and from health ----
const groups = ['orders/0', 'orders/1', 'totals/0', 'totals/1']
const health = d.health.map((h) => ({ t: h.t, s: h.s, cpu: h.cpu, mb: Math.round(h.rss / 1048576), durable: h.durable, g: Object.fromEntries(h.groups.filter((g) => USER.has(g[0])).map((g) => [`${g[0]}/${g[1]}`, { role: g[2], term: g[3], leader: g[4], commit: g[5], applied: g[6] }])) }))
const kill = d.events.find((e) => e.kind === 'kill')
const restart = d.events.find((e) => e.kind === 'start' && e.t > kill.t)
const end = Math.max(...d.events.map((e) => e.t))
const leaders = {}
for (const g of groups) {
  const segs = []
  let cur = null
  for (const h of health) {
    const x = h.g[g]
    if (x === undefined || x.role !== 'leads') continue
    if (cur === null || cur.s !== h.s || cur.term !== x.term) {
      if (cur !== null) segs.push(cur)
      cur = { s: h.s, term: x.term, from: h.t, to: h.t }
    } else cur.to = h.t
  }
  if (cur !== null) segs.push(cur)
  // The first seal by a new term's leader starts its segment exactly; a killed leader's ends at the kill.
  for (const seg of segs) {
    if (seg.term === 1) seg.from = 400
    if (seg.s === kill.s && seg.to < kill.t + 400 && seg.to > kill.t - 400) seg.to = kill.t
    if (seg.term > 1) {
      const [res, grp] = g.split('/')
      let first = Infinity
      for (const e of log) {
        if (e.r !== res || e.g !== +grp) continue
        for (const h of hops[e.n]) if (h.k === 'seal' && h.s === seg.s && h.t > kill.t && h.t < first) first = h.t
      }
      if (first < Infinity) seg.from = first
    }
  }
  segs[segs.length - 1].to = end
  leaders[g] = segs.map((x) => [x.from, x.to, x.s, x.term])
}
console.log('leaders', JSON.stringify(leaders))

// ---- Lives ----
const replay = new Map(d.replay.lines.map((l) => {
  const m = /^server (\d+) life (\d+): (\w+) \((\d+) inputs/.exec(l)
  return [`${+m[1] + 1}/${m[2]}`, { verdict: m[3], inputs: +m[4] }]
}))
const lives = []
for (const s of [1, 2, 3]) {
  const starts = d.events.filter((e) => e.s === s && e.kind === 'start')
  starts.forEach((st, k) => {
    const next = starts[k + 1]?.t ?? Infinity
    const up = d.events.find((e) => e.s === s && e.kind === 'up' && e.t > st.t && e.t < next)
    const open = d.events.find((e) => e.s === s && e.kind === 'open' && e.t > st.t && e.t < next)
    const ex = d.events.find((e) => e.s === s && e.kind === 'exit' && e.t > st.t && e.t < next)
    const killed = d.events.find((e) => e.s === s && e.kind === 'kill' && e.t > st.t && e.t < next)
    const tape = d.trace.tapes.find((x) => x.s + 1 === s && x.l === k + 1)
    const rp = replay.get(`${s}/${k + 1}`)
    lives.push({ s, l: k + 1, start: st.t, up: up?.t ?? null, upMs: up === undefined ? null : +/up in (\d+)/.exec(up.text)[1], open: open?.t ?? null, end: ex?.t ?? end, how: killed !== undefined ? 'SIGKILL' : 'stopped', tape: tape?.bytes ?? 0, inputs: rp?.inputs ?? 0, verdict: rp?.verdict ?? '?' })
  })
}

// Caught up: the restarted life's last fold of an entry committed before it started.
const second = lives.find((x) => x.s === kill.s && x.l === 2)
let caught = 0
let behind = 0
for (const e of log) {
  const hs = hops[e.n]
  const firstCommit = Math.min(...hs.filter((h) => h.k === 'commit' && !(h.s === second.s && h.l === 2)).map((h) => h.t))
  if (!(firstCommit < second.start)) continue
  const f = hs.find((h) => h.k === 'fold' && h.s === second.s && h.l === 2)
  if (f === undefined) continue
  behind++
  if (f.t > caught) caught = f.t
}
second.caught = caught
second.behind = behind
console.log('caught up at', caught, 'entries replayed in', behind)

// ---- Client writes and calls ----
const nOf = new Map(log.filter((e) => e.what === 'write').map((e) => [`${e.r}/${e.key}`, e.n]))
const refusedRec = new Map(log.filter((e) => e.what.startsWith('refused')).map((e) => [`${e.r}/${e.key}`, e.n]))
const writes = d.writes.map((w) => ({ k: w.k, key: `order-${w.k}`, sent: w.t - w.ms, ms: w.ms, code: w.code, n: nOf.get(`orders/order-${w.k}`) ?? null, o: nOf.get(`totals/o:order-${w.k}`) ?? null, sv: nOf.get(`totals/s:order-${w.k}`) ?? null })).sort((a, b) => a.sent - b.sent)
// A field write on an order's row, refused: the row's value and its write, from the log.
const amount = (k) => 1 + (k % 9)
const refused = (d.notes ?? []).map((f) => ({ k: f.k, key: `order-${f.k}.note`, row: `order-${f.k}`, field: 'note', value: 'gift', rowValue: amount(f.k), rowN: nOf.get(`orders/order-${f.k}`) ?? null, sent: f.t - f.ms, ms: f.ms, code: f.code, n: refusedRec.get(`orders/order-${f.k}`) ?? null })).sort((a, b) => a.sent - b.sent)
// Each call's recorded end, from the replay of the code that ran: a refusal's reason is there.
const recordedEnd = new Map((d.changes.find((c) => c.id === 'recorded')?.rows ?? []).map((x) => [x.path.join('.'), x.was.end]))
const callRec = new Map(log.filter((e) => e.r === 'orders' && e.what === 'call taken').map((e) => [e.key, e.n]))
const calls = d.calls.map((c) => ({ j: c.j, key: `call-${c.j}`, sent: c.t - c.ms, ms: c.ms, answer: c.answer, end: recordedEnd.get(`call-${c.j}`) ?? null, n: nOf.get(`orders/call-${c.j}`) ?? null, taken: callRec.get(`call-${c.j}`) ?? null })).sort((a, b) => a.sent - b.sent)

// ---- Changes ----
const changes = d.changes.map((c) => ({
  id: c.id, title: c.title, code: c.code, ms: c.ms, calls: c.calls,
  rows: c.rows.map((x) => ({ s: x.s + 1, l: x.l, link: x.link, ask: x.ask, key: x.path.join('.'), arg: x.arg, differs: x.differs, moved: x.moved, was: x.was, now: x.now })),
}))

const data = {
  project: d.project, took: d.took, servers: d.servers, kill: { s: kill.s, t: kill.t }, restart: restart.t,
  client: { started: d.events.find((e) => e.kind === 'client').t, stopped: d.events.filter((e) => e.kind === 'client')[1].t, pace: 50, callPace: 250 },
  events: d.events, lives, leaders, health, writes, refused, calls, log, hops: Object.fromEntries(Object.entries(hops).map(([n, hs]) => [n, hs.map(pack)])), system, changes,
  trace: { ms: d.trace.ms, said: d.trace.said },
}
fs.mkdirSync(path.dirname(out), { recursive: true })
fs.writeFileSync(out, JSON.stringify(data))
console.log(`wrote ${out}: ${(fs.statSync(out).size / 1e6).toFixed(2)} MB; log ${log.length}, writes ${writes.length}, refused ${refused.length}, calls ${calls.length}`)
