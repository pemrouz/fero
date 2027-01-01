// The door to a method (spec/METHODS.md, A9a; D1 and D2): where one may be called, checked before
// its handler runs (`call-path.1`), the forms a table takes, and the words none may be named
// (`methods.5`).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import type { Main } from '../main.ts'
import type { Ctx } from '../../client/src/types.ts'
import { CALL, LEADERSHIP, OPENED } from '../items.ts'
import { callItem, leadership, opened, outcome, settle, take, type Script } from './stub.ts'
import { P0, P1, asked, brief, finish, withMain } from './runs.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { BAD_PATH } from '../../client/src/codec/code.ts'
import { DEEP } from '../../client/src/key.ts'

/** `orders` opened with `methods` as they are given, both its groups led. */
const open = async (line: Script, m: Main, methods: unknown): Promise<ServerOpened> => {
  const p = fero('orders', { server: true, methods })
  line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [LEADERSHIP, leadership(1, true, 1)], [OPENED, opened(1)]))
  m.turn()
  return await p as ServerOpened
}

/** How each call since `calls` steps ended, those called below the root before the root's own, short. */
const ends = (line: Script, m: Main, calls = 0): unknown[] => [...line.judge.calls.slice(calls).flat().map(asked), ...finish(line, m).map(brief)]

/** Each place a call may name: its row's steps, its field's, and what it is at depth 1 and at depth 2 (null: no place there). */
const PATHS: readonly [string[], string[], string | null, string | null][] = [
  [[], [], 'root', 'root'],
  [[P0], [], 'row', 'partition'],
  [[P1], [], 'row', 'partition'],
  [[P0], ['a'], 'field', null],
  [[P0, 'k'], [], null, 'row'],
  [[P0, 'k'], ['a', 'b'], null, 'field'],
  [[P0, 'k', 'j'], [], null, null],
]
/** Where a method of each `at` is called, by the frame's pick 1. */
const TAKES: Readonly<Record<string, (place: string, depth: number) => boolean>> = {
  bare: (p) => p === 'root',
  row: (p) => p === 'row',
  partition: (p, depth) => p === (depth === 1 ? 'row' : 'partition'),
  any: () => true,
}

test('D1: a method is called where its table says, and a call elsewhere ends bad-path, its handler never run (call-path.1)', async () => {
  for (const depth of [1, 2]) {
    if (depth === 2) DEEP.add('orders')
    try {
      await withMain(async (line, m) => {
        const ran: string[] = []
        const run = (_: unknown, ctx: Ctx): string => { ran.push(String(ctx.at)); return 'ran' }
        await open(line, m, { bare: run, row: { at: 'row', run }, partition: { run, at: 'partition' }, any: { at: 'any', run } })
        let ask = 0
        for (const [rows, path, one, two] of PATHS) {
          const place = depth === 1 ? one : two
          for (const [method, takes] of Object.entries(TAKES)) {
            const what = `${method} on [${rows}] [${path}] at depth ${depth}`
            ran.length = 0
            const from = line.judge.calls.length
            line.takes.push(take([CALL, callItem(9, ask++, method, 1, rows, path)]))
            m.turn()
            await settle()
            const runs = place !== null && takes(place, depth)
            assert.deepEqual(ends(line, m, from), [runs ? ['ended', 'ran'] : [BAD_PATH, method === 'bare' ? 'root' : method]], what)
            assert.deepEqual(ran, runs ? [['orders', ...rows, ...path].join('.')] : [], what)
          }
        }
      })
    } finally {
      DEEP.delete('orders')
    }
  }
})

test('D1: a method is a function or { at, run }: anything else is config at the open, naming the method, with no call made', async () => {
  await withMain(async (line) => {
    const run = (): number => 1
    const no = async (sell: unknown, says: RegExp, hint: RegExp = /^Give a method as a function, called on the root, or as \{ at: 'row'/): Promise<void> => {
      const e = await outcome(fero('orders', { server: true, methods: { ping: run, sell } }))
      assert.ok(e instanceof FeroError && e.code === 'config', String(e))
      assert.match(e.message, says)
      assert.match(e.hint, hint)
    }
    for (const odd of [undefined, null, 1, 'x', [run], new Map([['at', 'row']])]) await no(odd, /the method sell, which is not a function/)
    await no({ run }, /the method sell, whose at is not text/)
    await no({ at: 7, run }, /whose at is not text/)
    for (const at of ['root', 'rows', 'field', '', 'toString']) await no({ at, run }, new RegExp(`whose at is '${at}'`))
    await no({ at: 'row' }, /whose run is not a function/)
    await no({ at: 'row', run: 1 }, /whose run is not a function/)
    await no({ at: 'row', run, once: true }, /with the key once/)
    await no({ get at() { return 'row' }, run }, /with the key at/)
    for (const later of ['view', 'pages', 'fold']) await no({ [later]: run }, new RegExp(`with the key ${later}`), new RegExp(`^Leave ${later} out: it is not built yet`))
    assert.deepEqual(line.calls, [], 'no call')
  })
})

test('D1: a bad-path that a handler lets through names no place, since its own method was called where it is', async () => {
  await withMain(async (line, m) => {
    await open(line, m, { sell: () => { throw refused('bad-path', 'orders', { reason: 'row', detail: 'a method that is called on a row' }) } })
    line.takes.push(take([CALL, callItem(9, 0, 'sell', 1, [])]))
    m.turn()
    await settle()
    assert.deepEqual(ends(line, m), [[BAD_PATH, 'fero: bad-path (refused): a method that is called on a row']])
  })
})

test('D1: the table is the open\'s own copy: app code that changes what it gave changes no method', async () => {
  await withMain(async (line, m) => {
    const sell = { at: 'row', run: () => 'first' }
    const given: Record<string, unknown> = { sell }
    await open(line, m, given)
    sell.at = 'any'
    sell.run = () => 'second'
    delete given['sell']
    line.takes.push(take([CALL, callItem(9, 0, 'sell', 1, [P0])], [CALL, callItem(9, 1, 'sell', 1, [])]))
    m.turn()
    await settle()
    assert.deepEqual(ends(line, m), [['ended', 'first'], [BAD_PATH, 'row']])
  })
})

/** Fero's words on a lens (pick 2), as the frame lists them. */
const EVERYWHERE = ['set', 'remove', 'touch', 'get', 'connect', 'changes', 'at', 'call', 'batch', 'past', 'scan',
  'then', 'toJSON', 'constructor', '$$typeof', 'asymmetricMatch', 'nodeType', 'subscribe', '']
const OPERATORS = ['eq', 'in', 'gt', 'gte', 'lt', 'lte', 'between', 'az', 'za', 'by', 'group', 'distinct', 'length', 'sum', 'avg',
  'min', 'max', 'median', 'filter', 'map', 'limit', 'reverse', 'byFn', 'lookup']

test('D2: a method named like a fero word where it would be called is bad-name at the open, naming it, with no call made; an operator\'s name is free on a row (methods.5)', async () => {
  const run = (): number => 1
  const forms: readonly [string, unknown][] = [['bare', run], ['partition', { at: 'partition', run }], ['any', { at: 'any', run }], ['row', { at: 'row', run }]]
  await withMain(async (line, m) => {
    for (const word of [...EVERYWHERE, ...OPERATORS]) {
      for (const [at, form] of forms) {
        if (at === 'row' && OPERATORS.includes(word)) continue
        const e = await outcome(fero('orders', { server: true, methods: { ping: run, [word]: form } }))
        assert.ok(e instanceof FeroError && e.code === 'bad-name', `${word} as ${at}: ${String(e)}`)
        assert.ok(e.message.includes(word === '' ? 'a method with an empty name' : `the method ${word}, `), e.message)
      }
    }
    assert.deepEqual(line.calls, [], 'no call')
    // Free names: an operator's on a row, and any other word, such as one every object inherits.
    const free = [...OPERATORS, 'toString', 'hasOwnProperty', 'close', 'name', 'Set']
    await open(line, m, Object.fromEntries(free.map((k) => [k, { at: 'row', run: () => k }])))
    free.forEach((k, ask) => { line.takes.push(take([CALL, callItem(9, ask, k, 1, [P0])])); m.turn() })
    await settle()
    assert.deepEqual(ends(line, m), free.map((k) => ['ended', k]))
  })
})
