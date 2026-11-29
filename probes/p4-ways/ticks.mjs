// Way 2: where the time goes, read from Node's own two profilers.
//
//   node ticks.mjs cpu <file.cpuprofile> [run.json]   the CPU profiler
//       (--cpu-prof): each sample's own line of source, sorted into the parts
//       of the work by what that line does; garbage collection is its own
//       entry. With the run's JSON line, only its counted seconds
//   node ticks.mjs cxx <isolate.log>       the tick profiler (--prof): the
//       ticks inside V8's own C++ code, named from the node binary's symbols
//       (Node's --prof-process cannot name them for a binary this large)
//
// Each prints a small table. A share is of every sample that is not idle.

import { readFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const [mode, file] = process.argv.slice(2)

// ── the CPU profile ─────────────────────────────────────────────────────────

// P4's own file, by where each part of it starts (probes/p4/p4.mjs).
let p4Lines = null
function p4Part(url, line) {
  if (p4Lines === null) {
    const src = readFileSync(fileURLToPath(url), 'utf8').split('\n')
    const at = (re) => src.findIndex((l) => re.test(l)) + 1
    p4Lines = { out: at(/^class Out/), ascii: at(/^function ascii/), slot: at(/^export function slotOf/), judge: at(/^  judge\(writes, n\)/), fold: at(/^  fold\(bytes\)/), cycle: at(/^  cycle\(writes, n\)/), writers: at(/^export class Writers/), src }
  }
  const L = p4Lines
  const text = L.src[line - 1] ?? ''
  if (line >= L.writers) return 'outside the window: making the records, the loop'
  if (line >= L.cycle) return /handIn|take\(/.test(text) ? 'P4: the two crossings' : 'P4: the judge (its maps and the encoder)'
  if (line >= L.fold) {
    if (/this\.versions\.set/.test(text)) return 'P4: the map of versions beside data'
    if (/this\.lane\(/.test(text)) return "data's other lane work (the loop, the batch, the commit)"
    return 'P4: the decoder'
  }
  if (line >= L.judge) return 'P4: the judge (its maps and the encoder)'
  if (line >= L.slot) return 'P4: the judge (its maps and the encoder)'
  if (line >= L.ascii) return 'P4: the decoder'
  if (line >= L.out) return 'P4: the judge (its maps and the encoder)'
  return 'other'
}

// The parts, tried in order on (function name, file, the line's own text).
const PARTS = [
  ['garbage collection', (fn) => fn === '(garbage collector)'],
  ['idle', (fn) => fn === '(idle)'],
  ['outside the window: making the records, the loop', (fn, f) => /p4-ways\/(lane|measure|batch|worker|prof)\.mjs$/.test(f)],
  ['P4: the two crossings', (fn, f) => f === '' && /^(handIn|take)$/.test(fn)],
  ['find the row by its key', (fn, f, t) => /store\.ts$/.test(f) && /^(get|has|slotOf|tableOf|identHit|verOf)$/.test(fn) || /(node|store)\.ts$/.test(f) && /Object\.hasOwn|prev = st\.obj\[key\]|st\.slotOf\(|keySlot\.get|tableOf\(/.test(t)],
  ['read, copy and store the row', (fn, f, t) => /(node|store)\.ts$/.test(f) && (/^(leafAt|pathCopy|shallowCopy|rowAt|writeSlot|updateLive)$/.test(fn) || /leafAt\(|Object\.is\(|pathCopy\(|shallowCopy\(|writeSlot\(|\[key as string\] = next|prev = st\.rowAt/.test(t))],
  ['the version column', (fn, f, t) => /store\.ts$/.test(f) && /^(verAppend|setVer|keepVersions)$/.test(fn) || /(node|store)\.ts$/.test(f) && /\bvers\b|setVer|verOf/.test(t)],
  ["data's record of the batch (a Map of changed rows)", (fn, f) => /node\.ts$/.test(f) && /^(recordUpdate|settle)$/.test(fn)],
  ["data's other lane work (the loop, the batch, the commit)", (fn, f) => /\/(kernel|seam|ops|api)\/[a-z]+\.ts$/.test(f)],
  ['other', () => true],
]
// The function a line sits in, read from the source: a sample in code that
// V8 inlined carries the inlined function's line under its caller's name.
const starts = new Map()
function enclosing(url, line) {
  if (!url.startsWith('file://')) return null
  let st = starts.get(url)
  if (st === undefined) {
    st = []
    const src = sources.get(url) ?? []
    for (let i = 0; i < src.length; i++) {
      const m = src[i].match(/^(?:export )?function\*? ?(\w+)|^  (?:private |static |get |\*)*(\w+)(?:<[^>]*>)?\(.*\)[^=;]*\{\s*$/)
      if (m) st.push([i + 1, m[1] ?? m[2]])
    }
    starts.set(url, st)
  }
  let name = null
  for (const [at, n] of st) {
    if (at > line) break
    name = n
  }
  return name
}
// A line outside the sampled function's own body came from code V8 inlined
// from another file: the profile gives the line, not the file. It is put in
// the first of data's files where that line sits in a function of the write
// path (only these are inlined into the lane's loop).
const WRITE_PATH = /^(leafAt|pathCopy|shallowCopy|rowAt|writeSlot|updateLive|slotOf|get|has|tableOf|identHit|recordUpdate|settle|written|canWriteNow|write|writeAdd|applyHot|verAppend|setVer|verOf)$/
let dataRoot = null
function ownRange(url, start) {
  enclosing(url, start)
  const st = starts.get(url) ?? []
  const next = st.find(([at]) => at > start)
  return [start, next ? next[0] - 1 : Infinity]
}
function place(url, fnStart, line) {
  if (!url.startsWith('file://')) return url
  const [a, b] = ownRange(url, fnStart)
  if (line >= a && line <= b) return url
  if (dataRoot === null) return url
  for (const f of ['/kernel/node.ts', '/kernel/store.ts', '/kernel/runtime.ts', '/seam/index.ts']) {
    const u = dataRoot + f
    lineOf(u, line)
    if (WRITE_PATH.test(enclosing(u, line) ?? '')) return u
  }
  return url
}
const partOf = (fn, f, url, line, text) =>
  /probes\/p4\/p4\.mjs$/.test(f) ? p4Part(url, line) : PARTS.find(([, test]) => test(/\.ts$/.test(f) ? enclosing(url, line) ?? fn : fn, f, text))[0]
const NAMES = [...PARTS.map(([n]) => n), 'P4: the judge (its maps and the encoder)', 'P4: the decoder', 'P4: the map of versions beside data']

const sources = new Map()
function lineOf(url, line) {
  if (!url.startsWith('file://')) return ''
  let lines = sources.get(url)
  if (lines === undefined) {
    try {
      lines = readFileSync(fileURLToPath(url), 'utf8').split('\n')
    } catch {
      lines = []
    }
    sources.set(url, lines)
  }
  return lines[line - 1] ?? ''
}

function cpu(path, runFile) {
  const p = JSON.parse(readFileSync(path, 'utf8'))
  // Keep only the samples in the counted seconds, when the run gives them; a
  // function's lines are then scaled by its share of samples kept.
  const win = runFile ? JSON.parse(readFileSync(runFile, 'utf8')).windowUs : null
  if (win) {
    const kept = new Map()
    let t = p.startTime
    for (let i = 0; i < p.samples.length; i++) {
      t += p.timeDeltas[i]
      if (t >= win[0] && t <= win[1]) kept.set(p.samples[i], (kept.get(p.samples[i]) ?? 0) + 1)
    }
    for (const n of p.nodes) {
      const k = kept.get(n.id) ?? 0
      const f = n.hitCount > 0 ? k / n.hitCount : 0
      n.hitCount = k
      if (n.positionTicks) {
        // whole samples: scale, then give the rounding rest to the largest line
        let sum = 0
        for (const pt of n.positionTicks) sum += (pt.ticks = Math.floor(pt.ticks * f))
        if (n.positionTicks.length && k > sum) n.positionTicks.reduce((a, b) => (b.ticks > a.ticks ? b : a)).ticks += k - sum
      }
    }
    p.startTime = win[0]
    p.endTime = win[1]
  }
  const by = new Map(NAMES.map((name) => [name, 0]))
  const lines = new Map()
  let all = 0
  for (const n of p.nodes) {
    const m = n.callFrame.url.match(/^(file:\/\/.*)\/(kernel|seam)\/[a-z]+\.ts$/)
    if (m) dataRoot = m[1]
  }
  for (const n of p.nodes) {
    const fn = n.callFrame.functionName
    const ticks = n.positionTicks?.length ? n.positionTicks : [{ line: n.callFrame.lineNumber + 1, ticks: n.hitCount }]
    let own = 0
    for (const { line, ticks: t } of ticks) {
      own += t
      lineOf(n.callFrame.url, line)
      const url = place(n.callFrame.url, n.callFrame.lineNumber + 1, line)
      const f = url.replace(/^file:\/\//, '')
      const text = lineOf(url, line)
      const part = partOf(fn, f, url, line, text)
      by.set(part, by.get(part) + t)
      if (part !== 'idle') {
        const k = `${part} | ${(/\.ts$/.test(f) && enclosing(url, line)) || fn || '(top)'} ${f.split('/').slice(-2).join('/')}:${line} ${text.trim().slice(0, 60)}`
        lines.set(k, (lines.get(k) ?? 0) + t)
      }
    }
    // hitCount and the position ticks agree; any rest goes to the function's own line
    if (n.hitCount > own) {
      const url = n.callFrame.url
      const f = url.replace(/^file:\/\//, '')
      const line = n.callFrame.lineNumber + 1
      const part = partOf(fn, f, url, line, lineOf(url, line))
      by.set(part, by.get(part) + n.hitCount - own)
    }
    all += n.hitCount
  }
  const busy = all - by.get('idle')
  const outside = by.get('outside the window: making the records, the loop')
  const gc = by.get('garbage collection')
  const work = busy - outside - gc
  const out = []
  const pc = (x, of) => ((100 * x) / of).toFixed(1).padStart(5) + ' %'
  out.push(`${path.split('/').pop()}: ${all} samples, ${busy} not idle, ${((p.endTime - p.startTime) / 1e6).toFixed(1)} s`)
  out.push(`part                                                     samples  of not idle  of the window's own work`)
  for (const [name, n] of [...by].sort((a, b) => b[1] - a[1])) {
    if (name === 'idle' || n === 0) continue
    const own = name === 'garbage collection' || name.startsWith('outside') ? '' : pc(n, work)
    out.push(`${name.padEnd(56)} ${String(n).padStart(7)}  ${pc(n, busy)}     ${own}`)
  }
  out.push('')
  out.push('the top lines (part | function file:line text)')
  for (const [k, n] of [...lines].sort((a, b) => b[1] - a[1]).slice(0, 25)) out.push(`${String(n).padStart(6)}  ${pc(n, busy)}  ${k}`)
  return out.join('\n')
}

// ── the tick log: V8's C++ ──────────────────────────────────────────────────

const STATE = ['JS', 'GC', 'PARSER', 'BYTECODE_COMPILER', 'COMPILER', 'OTHER', 'EXTERNAL', 'ATOMICS_WAIT', 'IDLE', 'LOGGING']
const GROUPS = [
  ["V8's string table (making a new key string the one copy V8 keeps, to look up an object's property)", /StringTable|String20ComputeAndSetRawHash|ComputeAndSetRawHash|StringHasher/],
  ['garbage collection: the young generation', /Scaveng|SemiSpace|NewSpace|PromoteObject|EvacuateNewSpace/],
  ['garbage collection: the old generation and marking', /MarkCompact|Marking|Mark[A-Z]|Sweep|Evacuat|PointersUpdating|Compaction|MemoryReducer|IncrementalMarking|ConcurrentMarking|Worklist/],
  ['garbage collection: the write barrier and remembered sets', /Barrier|RememberedSet|SlotSet|TypedSlot/],
  ['dictionary property store and lookup (the adopted row table)', /SetProperty|LookupIterator|NameDictionary|Dictionary|SetKeyedProperty|GetProperty|KeyedStore|KeyedLoad|JSObject.*Property/],
  ['Map tables growing (OrderedHashMap)', /OrderedHash/],
  ['allocation', /Alloc|Factory/],
]

function demangleAll(names) {
  try {
    return execFileSync('c++filt', { input: names.join('\n'), encoding: 'utf8', maxBuffer: 1 << 28 }).split('\n')
  } catch {
    return names
  }
}

function cxx(path) {
  const text = readFileSync(path, 'utf8')
  const lib = text.match(/^shared-library,([^,]*\/node[^,/]*),(0x[0-9a-f]+),(0x[0-9a-f]+)/m)
  if (!lib) throw new Error('p4-ways: the log names no node binary')
  const [, bin, loS, hiS] = lib
  const lo = BigInt(loS)
  const hi = BigInt(hiS)
  // Only the ticks between the two marks prof.mjs writes, when the log has them.
  const markAt = (name) => {
    const m = text.match(new RegExp(`^code-creation,[^,]*,[^,]*,(\\d+),[^\\n]*${name}`, 'm'))
    return m ? Number(m[1]) : null
  }
  const t0 = markAt('p4waysWindowStart')
  const t1 = markAt('p4waysWindowEnd')
  const inWindow = (l) => t0 === null || t1 === null || ((t) => t >= t0 && t <= t1)(Number(l.split(',')[2]))
  const ticks = text.split('\n').filter((l) => l.startsWith('tick,') && inWindow(l))
  const states = new Map()
  const pcs = []
  for (const l of ticks) {
    const f = l.split(',')
    const st = STATE[Number(f[5])] ?? f[5]
    states.set(st, (states.get(st) ?? 0) + 1)
    const v = BigInt(f[1])
    if (v >= lo && v < hi) pcs.push(v)
  }
  const syms = []
  for (const line of execFileSync('nm', ['-n', '-S', bin], { maxBuffer: 1 << 30, encoding: 'utf8' }).split('\n')) {
    const m = line.match(/^([0-9a-f]+) ([0-9a-f]+) [tTwW] (.*)$/)
    if (m) syms.push([BigInt('0x' + m[1]), BigInt('0x' + m[2]), m[3]])
  }
  syms.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
  const find = (v) => {
    let l = 0
    let h = syms.length - 1
    let r = -1
    while (l <= h) {
      const m = (l + h) >> 1
      if (syms[m][0] <= v) {
        r = m
        l = m + 1
      } else h = m - 1
    }
    return r >= 0 && v < syms[r][0] + syms[r][1] ? syms[r][2] : null
  }
  const count = new Map()
  for (const v of pcs) {
    const s = find(v) ?? '(no symbol)'
    count.set(s, (count.get(s) ?? 0) + 1)
  }
  const raw = [...count.keys()]
  const nice = demangleAll(raw)
  const named = new Map(raw.map((r, i) => [r, nice[i] || r]))
  const idle = states.get('IDLE') ?? 0
  const busy = ticks.length - idle
  const pc = (x) => ((100 * x) / busy).toFixed(1).padStart(5) + ' %'
  const out = []
  out.push(`${path.split('/').pop()}: ${ticks.length} ticks${t0 !== null && t1 !== null ? `, the counted ${((t1 - t0) / 1e6).toFixed(1)} s only` : ''}, ${busy} not idle`)
  out.push('by the state V8 was in: ' + [...states].sort((a, b) => b[1] - a[1]).map(([s, n]) => `${s} ${pc(n).trim()}`).join(', '))
  out.push(`ticks inside V8's own C++ code: ${pcs.length} (${pc(pcs.length).trim()})`)
  const groups = new Map(GROUPS.map(([g]) => [g, 0]))
  let rest = 0
  for (const [s, n] of count) {
    const g = GROUPS.find(([, re]) => re.test(named.get(s)))
    if (g) groups.set(g[0], groups.get(g[0]) + n)
    else rest += n
  }
  for (const [g, n] of [...groups].sort((a, b) => b[1] - a[1])) if (n > 0) out.push(`  ${pc(n)}  ${g}`)
  out.push(`  ${pc(rest)}  other C++`)
  out.push('the top C++ functions')
  for (const [s, n] of [...count].sort((a, b) => b[1] - a[1]).slice(0, 15)) out.push(`  ${pc(n)}  ${named.get(s).replace(/\(.*$/, '').slice(0, 110)}`)
  return out.join('\n')
}

if (mode === 'cpu') console.log(cpu(file, process.argv[4]))
else if (mode === 'cxx') console.log(cxx(file))
else {
  console.error('usage: node ticks.mjs cpu <file.cpuprofile> [run.json] | cxx <isolate.log>')
  process.exit(2)
}
