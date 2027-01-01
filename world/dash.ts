// The dashboard (spec/RECORDER.md 2.11): a sweep's seed lines read back, by configuration.
// It runs no seed; it reads lines and prints.
//
//   node world/dash.ts <file or folder>... [--html <file>]
//       prints the totals, then for each configuration: its seeds run, green and red; what it
//       does; its chaos in words; the lowest, middle and highest of each count of its green seed
//       lines; and each red seed with the two commands that keep its trace and view it. From a
//       folder it reads each `<config>.txt` named for a configuration the world has.
//       `--html` writes the same as one plain page, with a box that shows any one seed.
//       Exit 0 when nothing read is red, 1 when a seed or a run is red, 2 when it cannot run.
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { CONFIG, CONFIGS, type ConfigName, ROOT, callsMethods } from './wasm.ts'

/** `flow`'s own caps (crates/flow/src/lib.rs), and the world each configuration runs: a copy of `FullConfig` in crates/sim/src/full.rs, full_machines.rs, full_root.rs and full_far.rs, field for field. test/dash.test.ts holds the two equal. */
const FLOW = { ring_cap: 4 << 20, part_cap: 1 << 20, queue_cap: 8 << 20, frame_budget: 2 << 20 }
const BASE = {
  name: 'base', servers: 3, clients: 2, resources: ['orders', 'totals'],
  chaos: { ticks: 400, crash_per_1000: 20, crash_min: 3, crash_span: 10, cut_per_1000: 20, cut_min: 5, cut_span: 10, loss_per_1000: 50, client_loss_per_1000: 20, delay_min: 1, delay_span: 3 },
  heal_ticks: 300, scripted: true, ...FLOW, e01: false, changes: 'none', ping_ms: null as number | null, pace: false,
}
export type World = typeof BASE
const CALM = { cut_per_1000: 0, cut_min: 1, cut_span: 1, loss_per_1000: 0, client_loss_per_1000: 0, delay_min: 1, delay_span: 1 }
export const WORLDS: Readonly<Record<string, World>> = {
  base: BASE,
  solo: { ...BASE, name: 'solo', servers: 1, clients: 1, resources: ['orders'], chaos: { ...BASE.chaos, ...CALM }, scripted: false },
  derive: { ...BASE, name: 'derive' },
  crash: { ...BASE, name: 'crash', chaos: { ...BASE.chaos, crash_per_1000: 60 } },
  two: { ...BASE, name: 'two' },
  methods: { ...BASE, name: 'methods', scripted: false },
  behind: { ...BASE, name: 'behind', ring_cap: 8 << 10 },
  cut: { ...BASE, name: 'cut', ring_cap: 1 << 10 },
  'cut-one': { ...BASE, name: 'cut-one', ring_cap: 8 << 10, chaos: { ...BASE.chaos, crash_per_1000: 60 } },
  churn: { ...BASE, name: 'churn', ring_cap: 1 << 10, part_cap: 24, queue_cap: 256, frame_budget: 64 },
  still: { ...BASE, name: 'still', clients: 1, resources: ['orders'], chaos: { ...BASE.chaos, ticks: 16_000, crash_per_1000: 0, cut_per_1000: 0, loss_per_1000: 0, client_loss_per_1000: 0, delay_min: 1, delay_span: 1 }, scripted: false },
  disk: { ...BASE, name: 'disk', chaos: { ...BASE.chaos, crash_per_1000: 60 }, e01: true },
  grow: { ...BASE, name: 'grow', scripted: false, changes: 'grow' },
  heal: { ...BASE, name: 'heal', servers: 4, scripted: false, changes: 'heal' },
  wipe: { ...BASE, name: 'wipe', servers: 4, scripted: false, changes: 'wipe' },
  short: { ...BASE, name: 'short', ring_cap: 1 << 10, part_cap: 24, queue_cap: 256, frame_budget: 64, scripted: false, changes: 'short' },
  quiet: { ...BASE, name: 'quiet', ping_ms: 2 },
  directory: { ...BASE, name: 'directory', changes: 'directory' },
  dirhost: { ...BASE, name: 'dirhost', changes: 'dirhost' },
  pace: { ...BASE, name: 'pace', ring_cap: 1 << 10, part_cap: 24, queue_cap: 256, frame_budget: 64, pace: true },
  log: { ...BASE, name: 'log', ring_cap: 1 << 10 },
  'shared-root': { ...BASE, name: 'shared-root', scripted: false, e01: true, changes: 'shared' },
  'root-gone': { ...BASE, name: 'root-gone', scripted: false, e01: true, changes: 'sharedgone' },
  far: { ...BASE, name: 'far', scripted: false, chaos: { ...BASE.chaos, crash_span: 60, delay_span: 6 }, e01: true, changes: 'far' },
}
/** The heal's most calm ticks with the TypeScript clients (world/runner.ts; the test holds them to it). */
export const HEAL = { typescript: 4300, methods: 10_300 }

/** What each configuration does, in words written from the world's code (pick 6; no test holds them). */
const DOES: Record<ConfigName, string> = {
  base: 'Three servers and two clients, on `orders` and `totals`. Each client writes a row in about 3 of 10 ticks of the chaos, and client 0 follows all of `orders`; each server life writes rows of its own too. Each server\'s Node runs its own Raft over the world\'s disk, as the shell will.',
  solo: 'One server and one client, on `orders` alone. The server crashes and comes back, but no link is cut, no message is lost, and every message takes one tick.',
  derive: '`base`, and server 0 runs a deriver: it reads each write to `orders` and writes what it makes of it to `totals`, and must neither lose nor repeat one.',
  crash: '`derive` with crashes three times as likely, so the deriver\'s server dies and comes back in nearly every seed.',
  two: '`derive` with a second deriver under the same name, on server 1, so two derivers race on the same records.',
  methods: '`base` with no scripted frames. The clients call six methods of `totals`, which run on the servers and write rows; each call is replayed alone after the seed.',
  behind: '`derive` with `flow`\'s ring at 8 KiB. Each life of server 0 stops its deriver after 16 records, writes 64 rows past the ring, and starts it again, so it must read the log below the ring.',
  cut: '`behind`, but the world also cuts the old part of `orders`\' log before the deriver starts again, and a second deriver runs on server 1. The ring is 1 KiB, about two batches, and the stop comes after 4 records.',
  'cut-one': '`behind` with the cut of `orders`\' log, and crashes as in `crash`.',
  churn: '`base`, but the clients also remove rows, write a row again before its last write is answered, and set one field of a row. `flow` sends pictures in parts of 24 bytes from a ring of 1 KiB, and a link\'s queue holds one picture and not two, so the second picture of a whole waits for room (with a kernel thread a group, a queue a thread that holds a picture\'s head and few of its rows, so its rows wait); so a client away a while takes a fresh picture. Once a seed, row `p3` is removed while client 0 is away from it and is not written again. Each client lingers on a selection its links left for a second or not at all, drawn.',
  still: 'Three servers and one client, on `orders` alone, and no chaos at all. The client makes 10,000 whole-row sets, one a tick, over 100 rows; the recorder\'s byte and event pins are counted on it.',
  disk: '`base`, but a step\'s rows, written at once, are made durable by a flush that takes one of E-01\'s measured times, not one tick, and crashes are three times as likely, so a crash often loses rows written and not yet flushed.',
  lapse: '`base`, but client 0 stops once, for 1,710 ms, while one of its writes is open, so its session\'s lease lapses; its open writes must end `done` or `lapsed`.',
  'text-key': '`base`, but each server life also reads each resource through `data`: it builds ten views and a mirror at its open, and each is checked after every turn against the same view made fresh, against the views of any server that held the same rows, and at the end against the log.',
  grow: '`base` with no scripted frames, but only machine 0 starts at tick 0: machine 1 first starts at a tick from 20 to 119, machine 2 at one from 140 to 239, each with an empty dir. Red until the group grows as its machines come (spec/HEAL.md 5.1).',
  heal: '`base` with no scripted frames on four machines, one of them killed for good at a tick from 100 to 299. Red until the group heals to three voters, none of them the dead machine.',
  wipe: '`base` with no scripted frames, three names on four machines: one of the first three is killed for good at a tick from 100 to 299, and 3 to 12 ticks later the fourth starts under its name and address with an empty dir. Red until the wiped dir comes back as a new peer and the group heals the dead peer out.',
  short: '`churn` with no scripted frames, on machines whose disks run short: each has up to two spans, from a tick from 20 to 379 and 20 to 219 ticks long, with no free space or a little above the reserve. While its disk is short a server refuses writes `disk-full`, never a remove, and takes them again within 100 ms of the space coming back, with no one to ask.',
  quiet: '`base`, but each server\'s Node pings its members every 2 ms, so two pings fit an election and Node runs quiet copies: a group with nothing to do goes quiet, its leader sending no heartbeat and its followers no election tick, and wakes for a write, a lost leader or a link back (spec/HEAL.md 2.9).',
  directory: '`base` with the directory: one machine hosts its table, bound by the first take-over try, and each server announces what it opens there and withdraws what it closes. Each server life also opens `extra`, which no client asks, and closes it 20 to 119 ticks later. At the end the table must list each resource a live machine holds, and nothing else (spec/HEAL.md 5.1).',
  dirhost: '`directory`, but the host\'s machine is killed for good at a tick from 100 to 299, so another must take the table over and each server announce there again. Red at its end, as `heal` is, until the group heals the dead machine out.',
  pace: '`base`, but each client link carries at most 64 bytes its client has not read, and the rest wait at the server, so a client that stops reading holds its links back; `flow`\'s ring is 1 KiB, its pictures go in parts of 24 bytes, its queues hold 256 bytes and its frames 64. Each client stops reading once, for 30 to 149 ticks from a tick from 20 to 319, and every client\'s links are cut at one tick from 50 to 349, so all dial again at once. With the Rust driver, its reader alone stops, and grants a window of 0 to 64 KiB, so its links pause and its subscriptions skip to a fresh picture.',
  reads: '`disk`, but the clients also read rows fresh, from the group\'s leader, wait for a row to pass a test, and link rows of `totals`: a callback and a loop on each, ended together by `disconnect()`, a signal, an `until` or the loop\'s end, and made again. A fresh read must give the row at or past every version told `done` before it, and a loop\'s last turn must be the row as the log leaves it. Each client lingers for a second or not at all, drawn.',
  checked: '`methods`, but each server life opens both resources with a check, which turns down about one change in five by the row before and after it, and the clients also remove rows of `orders`. Each change in the log must pass the check again, and each refusal an app reads must be the check\'s word on a row the log held.',
  judge: '`methods` with no calls: beside what they do on `base`, the clients write to four rows of `orders` of their own with every operator, merges, pushes, touches, guards, ttls and batches. The log of each of those rows, and every answer told, must be what a plain model on JavaScript values makes of the same writes, one by one.',
  grouped: '`judge`, but what the clients write beside is four rooms of a resource whose rows are in groups, row by row, in batches and whole; and they call methods on the rooms and rows of another, each a step that acts alone there. They link rows, rooms and the whole of both, and read them once; each server life holds a link too. Each room a link or a read shows must be that room in the log after some whole write.',
  past: '`grouped` with `flow`\'s ring at 1 KiB, whose clients also read the past: a row, a room or a field as it was at a version, a cursor, a time, a count back, now or the start, to one of those. Each value, each commit walked and each step back must be what a plain fold of the log has there.',
  'derive-rows': '`judge` with a deriver on servers 0 and 1 that is given each row of `orders` after and before a record, and `flow`\'s ring at 1 KiB. Server 0 stops its deriver as on `behind`. A start reads the log from its beginning. Each row given must be the log\'s, whichever server and life it ran on, and `totals` must hold each row as it ends.',
  log: '`base` with `flow`\'s ring at 1 KiB, whose apps write rows `{ n }`, set `n` alone and remove rows. Each client also opens readers of `orders`\' log, at the root, at a row or below it, from the newest place, the earliest, a cursor, a time, a version or a count back, with windows from 0 to 64 KiB, and stops reading now and then; the world cuts `orders`\' log once. Each reader\'s entries must be exactly the log\'s from its start to its end.',
  'shared-root': '`base` with no scripted frames and `disk`\'s flushes, but the three servers run on one computer and share one root (spec/DISK.md 5.1): each opens both tables, one of them holds each group, and the others follow it in memory and send the writes of its clients there. A server that holds two groups fewer than another asks for one of its. A server dies, is stopped and lets go, or hangs past its lease and wakes, and once in some seeds the computer itself goes down; another then takes its groups and reads their lines. The clients read, wait and link as on `reads`, and call a method that reads its row fresh.',
  'root-gone': '`shared-root`, and once a seed `data/` or one table\'s folder is deleted under the servers. The Rust driver runs it. Red as meant: a table whose folder alone went, its id kept in `#held/`, is refused, and after `data/` went whole the driver\'s clients, which begin no stream again, are left behind (spec/DISK.md 5.1).',
  far: '`base` with no scripted frames, `disk`\'s flushes and crashes that last up to 62 ticks, whose servers save each group\'s rows as they go (spec/DISK.md 5.2). Its links are slower, a disk stalls now and then, and a leader keeps little in memory for a server that is behind. In half the seeds two of them first start late. A server that comes back to a group saved twice since is given the newest saved rows in place of the log it lacks, and its copy there is replaced by them.',
}
/** A configuration's words: the sentences above, and its fresh points from `CONFIG`. */
const does = (c: ConfigName): string => `${DOES[c]}${CONFIG[c].points === true ? ' Each server life also asks whether its copies have caught up (a fresh point).' : ''}`
const FRAMES = 'Once a seed, client 1 sends six bad frames, each on a link of its own at a tick drawn from 50 to 299: a byte flipped, another project\'s HELLO, a number written too long, a key named twice, a whole number written as a float, and a NaN written another way. A server must refuse each, or read it in its one legal form.'

/** The seed line's counts, and each in words (the server page's 2.1). */
const FIELDS = ['events', 'heal', 'crashes', 'cuts', 'lost', 'gains'] as const
const WORDS: Record<typeof FIELDS[number] | 'hash', string> = {
  events: 'calls the world made into a server or a client',
  hash: 'the hash of the seed\'s whole trace; a seed run again must give the same',
  heal: 'calm ticks after the chaos until every write was answered and every reader caught up',
  crashes: 'server crashes',
  cuts: 'times a server\'s links were cut',
  lost: 'link messages dropped, by chance or sent to a server down or cut off; each ends its link (since each server runs its own Raft, Raft\'s messages ride the links and are counted too)',
  gains: 'times a copy became its group\'s leader',
}
const SEED = /^(\S+) (\d+) \d+ [0-9a-f]{16} heal \d+ crashes \d+ cuts \d+ lost \d+ gains \d+$/
const RED = /^FAIL world (\S+) seed (\d+) (tick \d+|after tick \d+|at its end): /
const RUN_RED = /^FAIL (?:world|reach|client reach|lease|lapse|fresh|outputs|got) (\S+?): /
const KEEP = 'node world/run.ts --config {c} --seeds {s}..{s} --keep target/world/keep'
const VIEW = 'node world/view.ts target/world/keep/{c}-{s}'
const command = (t: string, c: string, s: number | string): string => t.replaceAll('{c}', c).replaceAll('{s}', String(s))

interface Seed { line: string, red: boolean }
interface Conf { name: ConfigName, seeds: Map<number, Seed>, repeats: number, oks: string[], runReds: string[] }
export interface Read { confs: Conf[], files: number, skipped: number, strays: string[] }

const isConfig = (c: string | undefined): c is ConfigName => (CONFIGS as readonly (string | undefined)[]).includes(c)

/** Reads the files' texts, in the order given (picks 2 and 3). */
export const read = (texts: readonly string[]): Read => {
  const by = new Map<ConfigName, Conf>()
  const conf = (c: ConfigName): Conf => by.get(c) ?? by.set(c, { name: c, seeds: new Map(), repeats: 0, oks: [], runReds: [] }).get(c) as Conf
  let skipped = 0
  const strays: string[] = []
  for (const text of texts) {
    for (const line of text.split('\n')) {
      const s = SEED.exec(line) ?? RED.exec(line)
      const seed = Number(s?.[2])
      if (s !== null && isConfig(s[1]) && Number.isSafeInteger(seed)) {
        const c = conf(s[1]), red = line.startsWith('FAIL'), had = c.seeds.get(seed)
        if (had !== undefined) c.repeats++
        if (had === undefined || (red && !had.red)) c.seeds.set(seed, { line, red })
      } else if (line.startsWith('ok world: ') && isConfig(line.split(' ')[2])) conf(line.split(' ')[2] as ConfigName).oks.push(line)
      else if (isConfig(RUN_RED.exec(line)?.[1])) conf(RUN_RED.exec(line)?.[1] as ConfigName).runReds.push(line)
      else if (line.startsWith('FAIL')) strays.push(line)
      else if (line !== '') skipped++
    }
  }
  return { confs: CONFIGS.filter((c) => by.has(c)).map((c) => by.get(c) as Conf), files: texts.length, skipped, strays }
}

const pct = (perMille: number): string => `${perMille / 10} %`
const ticks = (min: number, span: number): string => span === 1 ? `${min} tick${min === 1 ? '' : 's'}` : `${min} to ${min + span - 1} ticks`
const bytes = (n: number): string => n >= 1 << 20 ? `${n / (1 << 20)} MiB` : n >= 1 << 10 ? `${n / (1 << 10)} KiB` : `${n} bytes`

/** A configuration's chaos in words, from the copy of its `FullConfig` (pick 5). */
export const chaos = (c: ConfigName): string[] => {
  const k = CONFIG[c], w = WORLDS[k.world ?? c] as World, x = w.chaos
  return [
    `${x.ticks} ticks of chaos, a tick 1 ms of world time. Then the heal: ${x.cut_per_1000 === 0 ? '' : 'every cut ends, '}every server down comes back, and calm ticks run, at most ${callsMethods(c) ? HEAL.methods : HEAL.typescript}, until the world settles.`,
    x.crash_per_1000 === 0 ? 'No server crashes.' : `In ${pct(x.crash_per_1000)} of ticks a server, drawn at random, crashes and stays down ${ticks(x.crash_min, x.crash_span)}.`,
    x.cut_per_1000 === 0 ? 'No server\'s links are cut.' : `In ${pct(x.cut_per_1000)} of ticks a server's links are cut for ${ticks(x.cut_min, x.cut_span)}.`,
    x.loss_per_1000 + x.client_loss_per_1000 === 0 ? 'No message is lost.' : `${pct(x.loss_per_1000)} of messages between servers are lost, and ${pct(x.client_loss_per_1000)} of messages to or from a client.`,
    `A message takes ${ticks(x.delay_min, x.delay_span)}.`,
    `${k.servers} server${k.servers === 1 ? '' : 's'}, ${k.clients} client${k.clients === 1 ? '' : 's'}; ${k.derivers.length === 0 ? 'no deriver' : k.derivers.length === 1 ? `a deriver on server ${k.derivers[0]}` : `a deriver on each of servers ${k.derivers.join(' and ')}`}. flow's ring holds ${bytes(w.ring_cap)}; pictures go in parts of up to ${bytes(w.part_cap)}, frames up to ${bytes(w.frame_budget)}, a link's queue up to ${bytes(w.queue_cap)}.`,
    w.scripted ? FRAMES : 'No scripted frames.',
  ]
}

interface Spread { field: string, low: number, mid: number, high: number, at: number }
/** The lowest, middle (the lower of two) and highest of each count over the green seeds (pick 4). */
const spread = (c: Conf): Spread[] => {
  const green = [...c.seeds].filter(([, s]) => !s.red).map(([seed, s]) => ({ seed, n: s.line.split(' ') }))
  if (green.length === 0) return []
  return FIELDS.map((field, k) => {
    const vs = green.map((g) => ({ seed: g.seed, v: Number(g.n[k === 0 ? 2 : 3 + 2 * k]) })).sort((a, b) => a.v - b.v || a.seed - b.seed)
    const top = (vs.at(-1) as { v: number }).v
    return { field, low: (vs[0] as { v: number }).v, mid: (vs[Math.floor((vs.length - 1) / 2)] as { v: number }).v, high: top, at: (vs.find((x) => x.v === top) as { seed: number }).seed }
  })
}

interface Sum { conf: Conf, nums: number[], green: number, red: number, missing: number, spread: Spread[] }
const sum = (c: Conf): Sum => {
  const nums = [...c.seeds.keys()].sort((a, b) => a - b)
  const red = [...c.seeds.values()].filter((s) => s.red).length
  const missing = nums.length === 0 ? 0 : (nums.at(-1) as number) - (nums[0] as number) + 1 - nums.length
  return { conf: c, nums, green: nums.length - red, red, missing, spread: spread(c) }
}
const totals = (r: Read, sums: Sum[]): string => {
  const n = (f: (s: Sum) => number): number => sums.reduce((a, s) => a + f(s), 0)
  return `${sums.length} configurations, ${n((s) => s.nums.length)} seeds run, ${n((s) => s.green)} green, ${n((s) => s.red)} red, ${n((s) => s.conf.runReds.length) + r.strays.length} runs red; ${r.files} files read, ${r.skipped} lines skipped that are not seed lines`
}
const span = (s: Sum): string => `${s.nums.length} seeds run${s.nums.length === 0 ? '' : ` (${s.nums[0]} to ${s.nums.at(-1)})`}, ${s.green} green, ${s.red} red${s.conf.runReds.length === 0 ? '' : ', and the run is red'}` +
  `${s.missing === 0 ? '' : `; ${s.missing} seeds of that span have no line`}${s.conf.repeats === 0 ? '' : `; ${s.conf.repeats} lines repeat a seed`}`
const reds = (s: Sum): [number, Seed][] => [...s.conf.seeds].filter(([, x]) => x.red).sort((a, b) => a[0] - b[0])

/** The text (picks 11 and 12). */
export const text = (r: Read): string => {
  const sums = r.confs.map(sum), out = [`dash: ${totals(r, sums)}`, ...r.strays.map((l) => `  a red that names no configuration: ${l}`), '']
  for (const s of sums) {
    const c = s.conf.name
    out.push(`${c}: ${span(s)}`, `  what it does: ${does(c)}`, ...chaos(c).map((l, k) => `  ${k === 0 ? 'chaos:' : '      '} ${l}`))
    if (s.spread.length > 0) out.push(`  counts over ${s.green} green seeds: lowest, middle, highest (its seed)`)
    for (const p of s.spread) out.push(`    ${p.field.padEnd(8)} ${String(p.low).padStart(7)} ${String(p.mid).padStart(7)} ${String(p.high).padStart(7)} (seed ${p.at})`)
    for (const l of [...s.conf.oks, ...s.conf.runReds]) out.push(`  the run said: ${l}`)
    out.push(`  red seeds: ${s.red === 0 ? 'none' : s.red}`)
    for (const [seed, x] of reds(s)) out.push(`    ${x.line}`, `      keep: ${command(KEEP, c, seed)}`, `      view: ${command(VIEW, c, seed)}`)
    out.push('')
  }
  out.push('The seed line: <config> <seed> <events> <hash> heal <n> crashes <n> cuts <n> lost <n> gains <n>.')
  for (const [k, v] of Object.entries(WORDS)) out.push(`  ${k}: ${v}`)
  out.push(`Any seed's trace, from the repo's root: ${command(KEEP, '<c>', '<s>')}, then ${command(VIEW, '<c>', '<s>')}`)
  return out.join('\n') + '\n'
}

const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;')
const words = (s: string): string => esc(s).replace(/`([^`]+)`/g, '<code>$1</code>')
const STYLE = 'body{font:15px/1.45 system-ui,sans-serif;max-width:62em;margin:2em auto;padding:0 1em;color:#222}code,pre,.n{font-family:ui-monospace,monospace;font-size:13px}' +
  'table{border-collapse:collapse;margin:.5em 0}td,th{border:1px solid #ccc;padding:.2em .6em;text-align:left;vertical-align:top}.n{text-align:right}.red{color:#a00;font-weight:bold}' +
  'pre{background:#f6f6f6;padding:.5em;overflow-x:auto}h2{margin-top:1.6em;border-bottom:1px solid #ddd}#box{border:1px solid #bbb;padding:.6em 1em;background:#fafafa}'
/** The box's script (pick 10): the page's own data only, each text put in by textContent. */
const SCRIPT = `const D=JSON.parse(document.getElementById('data').textContent),c=document.getElementById('c'),s=document.getElementById('s'),o=document.getElementById('o')
const add=(p,t,x)=>{const e=document.createElement(t);if(x!==undefined)e.textContent=x;p.appendChild(e);return e}
const cmd=(t,k,n)=>t.split('{c}').join(k).split('{s}').join(n)
const show=()=>{o.replaceChildren();const k=c.value,n=s.value.trim(),f=D.configs[k];if(!/^\\d+$/.test(n)){add(o,'p','Type a seed number.');return}
const l=f.lines[String(Number(n))];add(o,'p',l===undefined?'No line was read for seed '+n+' of '+k+'.':(l.startsWith('FAIL')?'Red: ':'Green: ')+'seed '+Number(n)+' of '+k+'.')
if(l!==undefined){add(add(o,'pre'),'code',l);if(!l.startsWith('FAIL')){const u=add(o,'ul'),w=l.split(' ');D.fields.forEach((x,i)=>add(u,'li',x[0]+' '+w[i<2?2+i:2*i+1]+': '+x[1]))}}
add(o,'p','Its chaos:');const u=add(o,'ul');f.chaos.forEach((x)=>add(u,'li',x))
add(o,'p','To keep its trace, then follow a write through it (from the repo\\'s root):');add(add(o,'pre'),'code',cmd(D.keep,k,Number(n))+'\\n'+cmd(D.view,k,Number(n)))}
c.addEventListener('change',show);s.addEventListener('input',show);show()`

/** The page (pick 9): one file, its style, script and data inside, every text escaped. */
export const page = (r: Read): string => {
  const sums = r.confs.map(sum), h: string[] = []
  const data = { keep: KEEP, view: VIEW, fields: [['events', WORDS.events], ['hash', WORDS.hash], ...FIELDS.slice(1).map((f) => [f, WORDS[f]])],
    configs: Object.fromEntries(sums.map((s) => [s.conf.name, { chaos: chaos(s.conf.name), lines: Object.fromEntries([...s.conf.seeds].sort((a, b) => a[0] - b[0]).map(([n, x]) => [n, x.line])) }])) }
  h.push('<!DOCTYPE html>', '<html lang="en"><head><meta charset="utf-8"><title>The test world\'s runs</title>', `<style>${STYLE}</style></head><body>`, '<h1>The test world\'s runs</h1>',
    '<p>A seed is one run of the test world: servers and clients under chaos drawn from the seed, then a heal, then every check. It is green when every check held, and red when one failed. A seed always runs the same way, so any one can be run again and looked at.</p>',
    `<p>${esc(totals(r, sums))}.</p>`, ...r.strays.map((l) => `<p class="red">A red that names no configuration: <code>${esc(l)}</code></p>`), '<table><tr><th>configuration</th><th>seeds run</th><th>green</th><th>red</th><th>what it does</th></tr>')
  for (const s of sums) h.push(`<tr><td><a href="#${esc(s.conf.name)}">${esc(s.conf.name)}</a></td><td class="n">${s.nums.length}</td><td class="n">${s.green}</td><td class="n${s.red > 0 || s.conf.runReds.length > 0 ? ' red' : ''}">${s.red}${s.conf.runReds.length === 0 ? '' : ', and the run'}</td><td>${words(does(s.conf.name))}</td></tr>`)
  h.push('</table>', '<h2>Look at one seed</h2>', '<div id="box"><label>Configuration <select id="c">', ...sums.map((s) => `<option>${esc(s.conf.name)}</option>`),
    '</select></label> <label>Seed <input id="s" size="8" inputmode="numeric"></label><div id="o"></div></div>')
  for (const s of sums) {
    const c = s.conf.name
    h.push(`<h2 id="${esc(c)}">${esc(c)}</h2>`, `<p>${esc(span(s))}.</p>`, `<p>${words(does(c))}</p>`, '<ul>', ...chaos(c).map((l) => `<li>${esc(l)}</li>`), '</ul>')
    if (s.spread.length > 0) h.push(`<table><tr><th>over ${s.green} green seeds</th><th>lowest</th><th>middle</th><th>highest</th><th>its seed</th></tr>`,
      ...s.spread.map((p) => `<tr><td>${esc(p.field)}</td><td class="n">${p.low}</td><td class="n">${p.mid}</td><td class="n">${p.high}</td><td class="n">${p.at}</td></tr>`), '</table>')
    for (const l of [...s.conf.oks, ...s.conf.runReds]) h.push(`<p>The run said: <code>${esc(l)}</code></p>`)
    h.push(`<p>Red seeds: ${s.red === 0 ? 'none.' : s.red}</p>`)
    for (const [seed, x] of reds(s)) h.push(`<pre class="red">${esc(x.line)}</pre><pre>${esc(command(KEEP, c, seed))}\n${esc(command(VIEW, c, seed))}</pre>`)
  }
  h.push('<h2>The seed line</h2>', '<p><code>&lt;config&gt; &lt;seed&gt; &lt;events&gt; &lt;hash&gt; heal &lt;n&gt; crashes &lt;n&gt; cuts &lt;n&gt; lost &lt;n&gt; gains &lt;n&gt;</code></p><ul>',
    ...Object.entries(WORDS).map(([k, v]) => `<li><code>${esc(k)}</code>: ${esc(v)}</li>`), '</ul>',
    `<script type="application/json" id="data">${JSON.stringify(data).replace(/</g, '\\u003c').replace(/>/g, '\\u003e').replace(/&/g, '\\u0026')}</script>`, `<script>${SCRIPT}</script>`, '</body></html>', '')
  return h.join('\n')
}

/** The files to read: each named file, and each folder's `<config>.txt` in name order (pick 1). */
const filesOf = (p: string): string[] => statSync(p).isDirectory()
  ? readdirSync(p).sort().filter((f) => isConfig(/^(.+)\.txt$/.exec(f)?.[1])).map((f) => path.join(p, f))
  : [p]

const main = (argv: readonly string[]): number => {
  const paths: string[] = []
  let html: string | null = null
  for (let k = 0; k < argv.length; k++) {
    if (argv[k] === '--html') {
      html = argv[++k] ?? null
      if (html === null) return usage('--html names a file')
    } else if ((argv[k] as string).startsWith('--')) return usage(`no option ${argv[k]}`)
    else paths.push(argv[k] as string)
  }
  if (paths.length === 0) return usage('name a file or a folder of seed lines')
  let r: Read
  try {
    r = read(paths.flatMap(filesOf).map((f) => readFileSync(f, 'utf8')))
  } catch (e) {
    return usage((e as Error).message)
  }
  if (r.confs.every((c) => c.seeds.size === 0)) return usage(`no seed line in ${paths.join(', ')}`)
  process.stdout.write(text(r))
  if (html !== null) {
    mkdirSync(path.dirname(path.resolve(html)), { recursive: true })
    writeFileSync(html, page(r))
  }
  return r.strays.length > 0 || r.confs.some((c) => c.runReds.length > 0 || [...c.seeds.values()].some((s) => s.red)) ? 1 : 0
}
const usage = (why: string): number => {
  process.stderr.write(`world/dash.ts: ${why}\nusage: node world/dash.ts <file or folder>... [--html <file>]\n`)
  return 2
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'dash.ts')) process.exitCode = main(process.argv.slice(2))
