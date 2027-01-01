// The two monitors of an app's check (`checked.ts`; spec/RULES.md 6) on hand-made logs and
// refusals: green as it should go, and each red on its fault.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { byCheck, checksHold, turnsDown, worldCheck } from '../checked.ts'
import type { CallOp, History, WriteOp } from '../history.ts'
import type { Fold, Rec, Version } from '../log.ts'
import { MonitorRed } from '../monitor.ts'
import { versionText } from '../../client/src/codec/version.ts'

/** A change of row `a`: its value, and its batch and stream where the pair of a `twice` asks for them. */
interface Change { readonly value: unknown, readonly batch?: number, readonly stream?: bigint }
const folds = (...changes: Change[]): ReadonlyMap<string, Fold> => {
  const rows = new Map<string, Version[]>([['a', changes.map((c, k) => ({ seq: k + 1, value: c.value, rec: { batch: c.batch ?? k, stream: c.stream ?? 7n } as unknown as Rec }))]])
  return new Map([['orders', { rows } as unknown as Fold]])
}
const write = (value: unknown, answer: WriteOp['answer'], invoked = 0, answered = 1): WriteOp => ({ process: 0, resource: 'orders', row: 'a', slot: 1, value, guard: null, stream: 1n, number: 1n, invoked, answer, answered, reactions: 1 })
const call = (method: string, arg: number, answer: CallOp['answer']): CallOp => ({ process: 0, resource: 'orders', row: 'a', method, arg, invoked: 0, answer, answered: 1, reactions: 1 }) as unknown as CallOp
const history = (writes: WriteOp[], calls: CallOp[] = []): History => ({ writes, calls }) as unknown as History
const no = (code: string, reason?: unknown): { done: false, ok: false, code: string, outcome: string, reason?: unknown } => ({ done: false, ok: false, code, outcome: 'refused', reason })
const red = (f: () => unknown, monitor: string, re: RegExp): void => {
  assert.throws(f, (e: unknown) => e instanceof MonitorRed && e.message.startsWith(`monitor: ${monitor}:`) && re.test(e.message))
}

test('the check turns down one change in five, by both rows, and one of those in five by a throw', () => {
  assert.equal(worldCheck(3, undefined), true)
  assert.equal(worldCheck(4, 5), '5 to 4')
  assert.equal(worldCheck(undefined, 9), '9 to none')
  assert.throws(() => worldCheck(4, undefined), /none to 4/)
  assert.deepEqual(turnsDown(29, 0), { code: 'rule-threw', reason: '0 to 29' })
  assert.ok(byCheck(no('rule', '5 to 4')) && byCheck(no('rule', '')), 'an answer from the log has no reason')
  assert.ok(!byCheck(no('rule', '5 to 5')) && !byCheck(no('rule-threw', '5 to 4')) && !byCheck(no('rule', 'too much')) && !byCheck(no('conflict', '5 to 4')))
})

test('check-holds: changes the check takes are green, and one it turns down is red', () => {
  assert.equal(checksHold({ folds: folds({ value: 1 }, { value: 2 }, { value: 2 }, { value: undefined }, { value: 5 }), history: history([]) }).changes, 5)
  red(() => checksHold({ folds: folds({ value: 1 }, { value: 3 }, { value: 2 }), history: history([]) }), 'check-holds', /row a went from 1 to 3 at sequence 2, which its check turns down/)
  red(() => checksHold({ folds: folds({ value: 1 }, { value: 3 }), history: history([]) }), 'check-holds', /at sequence 2/)
})

test('check-holds: the two changes of a `twice` are one, in one batch of the slot\'s own stream alone', () => {
  // 1 to 3 is turned down, 1 to 4 is not.
  const pair = (batch: number, stream: bigint): Change[] => [{ value: 1 }, { value: 3, batch: 5, stream }, { value: 4, batch, stream }]
  assert.equal(checksHold({ folds: folds(...pair(5, 0n)), history: history([]) }).changes, 3)
  red(() => checksHold({ folds: folds(...pair(6, 0n)), history: history([]) }), 'check-holds', /1 to 3/)
  red(() => checksHold({ folds: folds(...pair(5, 7n)), history: history([]) }), 'check-holds', /1 to 3/)
  // A pair the check turns down, 4 to 10, whose second change alone it turns down too.
  red(() => checksHold({ folds: folds({ value: 3 }, { value: 4 }, { value: 9, batch: 5, stream: 0n }, { value: 10, batch: 5, stream: 0n }), history: history([]) }), 'check-holds', /9 to 10/)
})

test('check-saw: a refusal names a row the log held since the app last knew, or it is red', () => {
  const log = folds({ value: 1 }, { value: 5 }, { value: 2 })
  const done = (seq: number): WriteOp['answer'] => ({ done: true, version: { epoch: 0, seq }, text: versionText(0, seq) })
  assert.deepEqual(checksHold({ folds: log, history: history([write(4, no('rule', '5 to 4'))], [call('stamp', 7, no('rule', '2 to 7')), call('twice', 3, no('rule', '5 to 4'))]) }), { changes: 3, writes: 1, calls: 2 })
  red(() => checksHold({ folds: log, history: history([write(4, no('rule', 'no'))]) }), 'check-saw', /its check does not say/)
  red(() => checksHold({ folds: log, history: history([write(1, no('rule', '8 to 1'))]) }), 'check-saw', /no row the log held since its start gives that/)
  // The row was at 5 only before the third change, whose version the app was told before it asked.
  red(() => checksHold({ folds: log, history: history([write(2, done(3)), write(4, no('rule', '5 to 4'), 2, 3)]) }), 'check-saw', /since sequence 3 gives that/)
  assert.equal(checksHold({ folds: log, history: history([write(2, done(3), 0, 3), write(4, no('rule', '5 to 4'), 2, 4)]) }).writes, 1, 'told after the ask, it binds nothing')
  red(() => checksHold({ folds: log, history: history([], [call('stamp', 6, no('rule', '5 to 4'))]) }), 'check-saw', /stamp\(6\) on orders row a told rule/)
})
