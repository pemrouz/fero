// The commit object's records and its cut at depth 2 (spec/LOG.md pick 11, test C5), against frames
// the tests write.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { versionText } from '../src/codec/version.ts'
import { type Step } from '../src/codec/change.ts'
import { type Commit, type Entry as Diffed, commit, deliver } from '../src/fold.ts'
import { LiveLink } from '../src/connect.ts'
import { FeroError } from '../src/error.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { Script, opened, settle, type Any } from './script.ts'
import { J, K, M, go, keeper, slot } from './reading.ts'

// A run that switches a rule off itself (RULE_OFF, tools/bite.mjs) keeps it off for the file: a
// test that switches one off for itself skips.
const ruleRun = (t: { skip: (m: string) => void }): boolean => {
  if ((process.env.RULE_OFF ?? '') === '') return false
  t.skip('a rule is off for the run')
  return true
}

/** One slot's place. */
const at = (sl: number, seq: number, epoch = 0): { slot: number, at: { epoch: number, seq: number } } => ({ slot: sl, at: { epoch, seq } })

// ---- C5: the commit object's records, and the depth 2 cut ----

test('C5: a connect commit\'s c.recs() is its run\'s records as Rec, frozen, made once and shared by the links; c.text() their JSON, made once; a partition\'s holds its row\'s alone (commit-object.4)', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const a = keeper()
  const b = keeper()
  const row = keeper()
  f.data.connect(a.fn)
  f.data.connect(b.fn)
  f.data[K].connect(row.fn)
  await settle()
  s.commit([
    { type: 'update', rows: [K], path: ['n'], at: null, value: 5 },
    { type: 'update', rows: [J], path: [], at: null, value: { n: 6 } },
    { type: 'remove', rows: [K], path: ['gone'], at: null, value: undefined },
  ])
  await settle()
  const c = a.got.at(-1)!.c
  assert.equal(c, b.got.at(-1)!.c, 'one commit object')
  const recs = c.recs()
  assert.deepEqual(recs, [
    { type: 'update', key: [K, 'n'], value: 5 },
    { type: 'update', key: [J], value: { n: 6 } },
    { type: 'remove', key: [K, 'gone'], value: undefined },
  ])
  assert.ok(Object.isFrozen(recs) && recs.every((x: Any) => Object.isFrozen(x)))
  assert.equal(c.recs(), recs, 'made once')
  assert.equal(c.text(), JSON.stringify(recs))
  assert.equal(c.text(), c.text())
  assert.deepEqual(row.got.at(-1)!.c.recs(), [{ type: 'update', key: [K, 'n'], value: 5 }, { type: 'remove', key: [K, 'gone'], value: undefined }], 'its row\'s records alone')
})

test('C5: where no record made the commit, each row put is a whole-row set and each row gone a remove: a first commit, and a skip\'s picture (V5-102); text() refuses bytes', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const k = keeper()
  f.data.connect(k.fn)
  await settle()
  const byKey = (recs: readonly Any[]): Any[] => [...recs].sort((x, y) => (x.key[0] < y.key[0] ? -1 : 1))
  assert.deepEqual(byKey(k.got[0]!.c.recs()), byKey([{ type: 'update', key: [K], value: { n: 1 } }, { type: 'update', key: [J], value: { n: 2 } }]))
  // Bytes have no JSON text.
  s.put({ [M]: new Uint8Array([1, 2]) })
  await settle()
  const c = k.got.at(-1)!.c
  assert.ok(c.recs()[0].value instanceof Uint8Array)
  assert.throws(() => c.text(), (e: unknown) => e instanceof FeroError && /recs\(\)/.test(e.hint))
  // A skip's picture: K newer, J and M gone.
  const ss = s.subs.filter((x) => x.sub.selector === 1 && x.sub.group === 0).at(-1)!
  s.auto.deltas = false
  const place = [...Array(2048).keys()].map((sl) => at(sl, sl === slot(K) ? 9 : (s.book().seq.get(sl) ?? 0)))
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place, rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: { n: 9 } }] })
  await go(s)
  assert.deepEqual(s.faults, [])
  assert.deepEqual(byKey(k.got.at(-1)!.c.recs()), byKey([{ type: 'remove', key: [J], value: undefined }, { type: 'remove', key: [M], value: undefined }, { type: 'update', key: [K], value: { n: 9 } }]))
})

test('C5: with commit-object.4 off a commit gives no records', async (t) => {
  if (ruleRun(t)) return
  const s = new Script()
  const f: Any = await opened(s)
  const k = keeper()
  f.data.connect(k.fn)
  await settle()
  switchOff('commit-object.4')
  try {
    s.put({ [K]: 1 })
    await settle()
    assert.deepEqual(k.got.at(-1)!.c.recs(), [])
  } finally {
    switchAllOn()
  }
})

/** A link of a selection of depth 2 below partition `p`: on row `path[0]`, or a field below it. */
const deepLink = (path: readonly Step[], value: () => unknown, got: Commit[]): LiveLink => {
  const l = new LiveLink({
    resource: 'chat', ready: () => true, value: () => value(), cursor: () => '', first: () => commit({ lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }, true, [], undefined, undefined, () => ''),
    drop: () => {}, print: () => {},
  }, path, (_v, c) => { got.push(c) })
  l.first = 'done'
  return l
}

const tally = { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }
const entry = (key: string, n: number): Diffed => Object.freeze({ type: 'update' as const, key, partition: 'room', row: { n }, prev: undefined, version: versionText(0, n) })

test('C5: at depth 2 a row link\'s and a field link\'s commit holds its row\'s entries and records alone, one object for the links of a row (commit-object.3)', () => {
  const rows = new Map<string, unknown>([['m1', { n: 1, text: 'a' }], ['m2', { n: 2 }]])
  const g1: Commit[] = []
  const g2: Commit[] = []
  const g3: Commit[] = []
  const gAll: Commit[] = []
  let round = 0
  const links = [
    deepLink(['m1'], () => ({ ...(rows.get('m1') as object), round }), g1),
    deepLink(['m1', 'n'], () => round, g2),
    deepLink(['m2'], () => ({ ...(rows.get('m2') as object), round }), g3),
    deepLink([], () => round, gAll),
  ]
  round = 1
  const recs = [{ type: 'update' as const, rows: ['room', 'm1'], path: ['n'], at: null, value: 1 }, { type: 'update' as const, rows: ['room', 'm2'], path: [], at: null, value: { n: 2 } }]
  deliver(tally, links, () => commit(tally, false, [entry('m1', 1), entry('m2', 2)], 5, undefined, () => '', () => recs), () => {}, 2)
  const [c1, c2, c3, cAll] = [g1[0], g2[0], g3[0], gAll[0]] as Commit[]
  assert.ok(c1 !== undefined && c2 !== undefined && c3 !== undefined && cAll !== undefined)
  assert.equal(c1, c2, 'one object for the links of a row')
  assert.deepEqual(c1.diff.map((e) => e.key), ['m1'])
  assert.deepEqual(c3.diff.map((e) => e.key), ['m2'])
  assert.deepEqual(cAll.diff.map((e) => e.key), ['m1', 'm2'], 'the partition\'s link takes the whole commit')
  assert.deepEqual(c1.recs().map((r) => r.key), [['room', 'm1', 'n']])
  assert.deepEqual(c3.recs().map((r) => r.key), [['room', 'm2']])
  assert.equal(c1.time, 5)
})

test('C5: with commit-object.3 off a row link at depth 2 takes the whole commit', (t) => {
  if (ruleRun(t)) return
  switchOff('commit-object.3')
  try {
    const got: Commit[] = []
    deliver(tally, [deepLink(['m1'], () => 2, got)], () => commit(tally, false, [entry('m1', 1), entry('m2', 2)], 5, undefined, () => ''), () => {}, 2)
    assert.deepEqual(got[0]?.diff.map((e) => e.key), ['m1', 'm2'], 'the whole commit')
  } finally {
    switchAllOn()
  }
})
