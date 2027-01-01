// The config reader's tables (spec/SURFACE.md 5.7, T1 to T9): the order of the layers and the name
// rung (`config-cascade.1`), keys and values judged (`config-cascade.2`), the process's keys
// (`config-cascade.3`), the files' form, the opens, and the scan that holds the one reader.
// Each test gives server/config.ts its sources (the flags, the variables, the folders and a file
// reader), never the process's, but T8's last row, which shows a world never reads the process's
// own.
import { afterEach, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'
import { type OpenConfig, type Runs, type Sources, NOT_CONFIG, PROCESS_KEYS, addonNamed, moduleNamed, commandConfig, developing, fileText, openConfig, outside, rungOf, sourcesSeam, unlike } from '../config.ts'
import { readOpt } from '../opt-file.ts'
import { fero } from '../index.ts'
import { aroundMain, outcome } from './stub.ts'
import type { Settings } from '../line.ts'
import { FeroError } from '../../client/src/error.ts'
import { useClient } from '../../client/src/index.ts'
import type { Client } from '../../client/src/client.ts'
import { mask } from '../../tools/rule-scan.mjs'

const repo = fileURLToPath(new URL('../../', import.meta.url))

// ── Sources made by hand ────────────────────────────────────────────────────────────────────

interface Made {
  argv?: string[]
  env?: Record<string, string>
  /** Files by path; `/w/app/package.json` is there unless `files` names its own. */
  files?: Record<string, string>
  cwd?: string | null
  home?: string | null
}

const PROJECT_FILE = '/w/app/fero.opt.ts'
const HOME_FILE = '/h/fero.opt.ts'

const sources = (m: Made = {}): Sources => {
  const files = m.files ?? { '/w/app/package.json': '{}' }
  return {
    argv: m.argv ?? [],
    env: m.env ?? {},
    cwd: m.cwd === undefined ? '/w/app' : m.cwd,
    home: m.home === undefined ? '/h' : m.home,
    read: (f) => {
      const t = files[f]
      if (t === '<unreadable>') throw Object.assign(new Error(`EACCES: permission denied, open '${f}'`), { code: 'EACCES' })
      return t ?? null
    },
    real: (f) => f,
  }
}

const opt = (o: Record<string, unknown>): string => `export default ${JSON.stringify(o)}\n`

/** A refusal `config` whose message matches each pattern. */
const isConfig = (x: unknown, ...words: RegExp[]): void => {
  assert.ok(x instanceof FeroError, `not a FeroError: ${x instanceof Error ? x.message : JSON.stringify(x)}`)
  assert.equal(x.code, 'config', x.message)
  assert.equal(x.outcome, 'refused')
  for (const w of words) assert.match(x.message, w)
}

const notError = <T>(x: T | FeroError): T => {
  if (x instanceof FeroError) assert.fail(`refused: ${x.message} (${x.hint})`)
  return x
}

/** What a server started by an open with this call runs with, its folder's own too (T4). The name has no rung. */
const settings = (call: Record<string, unknown>, s: Sources): Settings | FeroError => {
  const c = openConfig('-', call, false, s)
  return c instanceof FeroError ? c : c.settings() as Settings | FeroError
}
/** The project of a client started by an open whose call gives `name`, or nothing. */
const projectOf = (name: string | undefined, s: Sources): string | FeroError => {
  const c = openConfig('-', name === undefined ? {} : { project: name }, false, s)
  return c instanceof FeroError ? c : c.project()
}

const HOSTS = ['a:1', 'b:2', 'c:3', 'd:4', 'e:5', 'f:6']
const BASE = { project: 'shop', hosts: HOSTS, me: 0, dir: '/d' }
/** A server's call with every key but `key`. */
const without = (key: string): Record<string, unknown> => Object.fromEntries(Object.entries(BASE).filter(([k]) => k !== key))

afterEach(() => { sourcesSeam(null) })

// ── T1, the order (`config-cascade.1`) ──────────────────────────────────────────────────────

type Rung = 'flag' | 'call' | 'env' | 'project' | 'home'
const ORDER: readonly Rung[] = ['flag', 'call', 'env', 'project', 'home']

/** Sources and a call that set `key` on every rung from `top` down, each to its own value. */
const rungs = (key: string, vals: Partial<Record<Rung, unknown>>, top: number, base: Record<string, unknown>, name?: string): { s: Sources, call: Record<string, unknown> } => {
  const argv: string[] = []
  const env: Record<string, string> = {}
  const files: Record<string, string> = { '/w/app/package.json': '{}' }
  const call = { ...base }
  for (const r of ORDER.slice(top)) {
    const v = vals[r]
    if (v === undefined) continue
    const text = Array.isArray(v) ? v.join(',') : String(v)
    const spelled = name === undefined ? key : `${name}.${key}`
    if (r === 'flag') argv.push(`--fero.${spelled}=${text}`)
    if (r === 'call') call[key] = v
    if (r === 'env') env[`FERO_${spelled.replaceAll('.', '_').toUpperCase()}`] = text
    const obj = name === undefined ? { [key]: v } : { [name]: { [key]: v } }
    if (r === 'project') files[PROJECT_FILE] = opt(obj)
    if (r === 'home') files[HOME_FILE] = opt(obj)
  }
  return { s: sources({ argv, env, files }), call }
}

test('T1: each rung of a server\'s keys is beaten by the one above it, and none at all is config (config-cascade.1)', () => {
  const cases: [string, Partial<Record<Rung, unknown>>, unknown[]][] = [
    ['dir', { flag: '/f', call: '/c', env: '/e', project: '/p', home: '/h' }, ['/f', '/c', '/e', '/p', '/h']],
    ['project', { flag: 'f', call: 'c', env: 'e', project: 'p', home: 'h' }, ['f', 'c', 'e', 'p', 'h']],
    // me is never in a file (5.7's table): flag, call, variable, then none.
    ['me', { flag: 4, call: 3, env: 2 }, [4, 3, 2]],
  ]
  for (const [key, vals, want] of cases) {
    for (let top = 0; top < ORDER.length; top++) {
      const { s, call } = rungs(key, vals, top, without(key))
      const got = settings(call, s)
      const expect = want[top]
      if (expect === undefined) {
        isConfig(got, new RegExp(`no ${key}, beside `))
        continue
      }
      assert.equal(notError(got)[key as keyof typeof BASE], expect, `${key} from ${ORDER[top]}`)
    }
  }
})

test('T1: the open\'s server and a client\'s hosts, each rung beaten by the one above it (config-cascade.1)', () => {
  // The call's own value is the open's to read: the cascade gives none over it. A true above a
  // false of this resource is the sticky pin's refusal (T2), so the order is read as a false
  // above trues, and a true with nothing below it.
  for (let top = 0; top < ORDER.length; top++) {
    const rung = ORDER[top] as Rung
    const over = rungs('server', Object.fromEntries(ORDER.map((r) => [r, r !== rung])), top, {})
    assert.equal(notError(openConfig('orders', over.call, false, over.s)).server, rung === 'call' ? undefined : false, `server false from ${rung}, over trues`)
    const alone = rungs('server', { [rung]: true }, top, {})
    assert.equal(notError(openConfig('orders', alone.call, false, alone.s)).server, rung === 'call' ? undefined : true, `server true from ${rung}`)
  }
  assert.equal(notError(openConfig('orders', {}, false, sources())).server, undefined, 'server from nothing')
  const hosts: unknown[] = [['f:1'], undefined, ['e:1', 'e:2'], ['p:1'], ['h:1'], undefined]
  const lists = { flag: ['f:1'], call: ['c:1'], env: ['e:1', 'e:2'], project: ['p:1'], home: ['h:1'] }
  for (let top = 0; top <= ORDER.length; top++) {
    const { s, call } = rungs('hosts', lists, top, {})
    const c = notError(openConfig('orders', call, false, s)) as OpenConfig
    assert.deepEqual(c.seeds(), hosts[top] && { hosts: hosts[top] }, `hosts from ${ORDER[top] ?? 'nothing'}`)
  }
})

test('T1: a client\'s rendezvous comes from every layer too, and hosts from any go before it (config-cascade.1)', () => {
  const at = (m: Made, call: Readonly<Record<string, unknown>> = {}): unknown => notError(openConfig('orders', call, false, sources(m))).seeds()
  const file = (o: Record<string, unknown>): Made => ({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt(o) } })
  assert.deepEqual(at({ argv: ['--fero.rendezvous=127.0.0.1:1'], env: { FERO_RENDEZVOUS: '127.0.0.1:2' } }), { rendezvous: '127.0.0.1:1' })
  assert.deepEqual(at({ env: { FERO_RENDEZVOUS: '127.0.0.1:2' } }), { rendezvous: '127.0.0.1:2' })
  assert.deepEqual(at(file({ rendezvous: '127.0.0.1:3' })), { rendezvous: '127.0.0.1:3' })
  assert.equal(at({ env: { FERO_RENDEZVOUS: '127.0.0.1:2' } }, { rendezvous: ['127.0.0.1:4', '127.0.0.1:5'] }), undefined, 'the call\'s own, a list')
  assert.deepEqual(at({ argv: ['--fero.rendezvous=127.0.0.1:1'], ...file({ hosts: ['h:1'] }) }), { hosts: ['h:1'] })
  assert.equal(at({ env: { FERO_RENDEZVOUS: '127.0.0.1:2' } }, { hosts: 'h:1' }), undefined, 'the call\'s hosts')
  isConfig(at({ env: { FERO_RENDEZVOUS: 'd' } }), /rendezvous "d" from FERO_RENDEZVOUS/)
})

test('T1: a flag is read as --fero.k=v, --fero.k v or bare, and none after -- (config-cascade.1)', () => {
  const s = (argv: string[]): Sources => sources({ argv })
  assert.equal(notError(openConfig('orders', {}, false, s(['--fero.server=false']))).server, false)
  assert.equal(notError(openConfig('orders', {}, false, s(['--fero.server', 'false']))).server, false)
  assert.equal(notError(openConfig('orders', {}, false, s(['--fero.server']))).server, true)
  assert.equal(notError(openConfig('orders', {}, false, s(['--fero.server', '--other']))).server, true)
  assert.equal(notError(openConfig('orders', {}, false, s(['x', '--', '--fero.server']))).server, undefined)
  // A word that is not fero's is not fero's to judge.
  assert.equal(notError(openConfig('orders', {}, false, s(['--ferocious', '--feroz=1', 'fero.server']))).server, undefined)
})

// ── T2, the name rung (`config-cascade.1`) ──────────────────────────────────────────────────

test('T2: orders\' rung beats the global one in every layer; another name\'s rung is not read (config-cascade.1)', () => {
  const layers: Made[] = [
    { argv: ['--fero.server=true', '--fero.orders.server=false', '--fero.hosts=g:1', '--fero.orders.hosts=o:1'] },
    { argv: ['--fero.orders.server=false', '--fero.server=true', '--fero.orders.hosts=o:1', '--fero.hosts=g:1'] },
    { env: { FERO_SERVER: 'true', FERO_ORDERS_SERVER: 'false', FERO_HOSTS: 'g:1', FERO_ORDERS_HOSTS: 'o:1' } },
    { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ server: true, hosts: ['g:1'], orders: { server: false, hosts: ['o:1'] } }) } },
    { files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ server: true, hosts: ['g:1'], orders: { server: false, hosts: ['o:1'] } }) } },
  ]
  for (const m of layers) {
    const c = notError(openConfig('orders', {}, false, sources(m)))
    assert.equal(c.server, false, JSON.stringify(m))
    assert.deepEqual(c.seeds(), { hosts: ['o:1'] }, JSON.stringify(m))
    // The rung is read lowercased, as the name is.
    assert.equal(notError(openConfig('Orders', {}, false, sources(m))).server, false)
    // At another name, orders' rung is not read: the global one is.
    const t = notError(openConfig('totals', {}, false, sources(m)))
    assert.equal(t.server, true, JSON.stringify(m))
    assert.deepEqual(t.seeds(), { hosts: ['g:1'] })
  }
  // The layer comes first, then the rung inside it: a global flag beats a variable's rung.
  const mixed = sources({ argv: ['--fero.server=false'], env: { FERO_ORDERS_SERVER: 'true' } })
  assert.equal(notError(openConfig('orders', {}, false, mixed)).server, false)
  // A rung beats the global one below it in the same layer, not the call above it.
  assert.equal(notError(openConfig('orders', { server: false }, false, sources({ env: { FERO_ORDERS_SERVER: 'true' } }))).server, undefined)
})

test('T2: the client pin is sticky: server true above a false of this resource, from any layer or rung, is config naming both (config-cascade.2)', () => {
  const pinned: [Record<string, unknown>, Made, RegExp][] = [
    [{ server: false }, { argv: ['--fero.server'] }, /server true from --fero\.server, while server false from the call keeps it a client/],
    [{}, { argv: ['--fero.server'], env: { FERO_ORDERS_SERVER: 'false' } }, /server true from --fero\.server, while server false from FERO_ORDERS_SERVER/],
    [{}, { env: { FERO_ORDERS_SERVER: 'true', FERO_SERVER: 'false' } }, /server true from FERO_ORDERS_SERVER, while server false from FERO_SERVER/],
    [{ server: true }, { env: { FERO_SERVER: 'false' } }, /server true from the call, while server false from FERO_SERVER/],
    [{}, { argv: ['--fero.orders.server=1'], files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ server: false }) } }, /server true from --fero\.orders\.server, while server false from the home folder's fero\.opt\.ts/],
  ]
  for (const [call, m, re] of pinned) {
    const e = openConfig('orders', call, false, sources(m))
    isConfig(e, re)
    assert.match((e as FeroError).hint, /server: false keeps a resource a client from any layer/)
    assert.equal((e as FeroError).resource, 'orders')
  }
  // Another resource's false is not this one's pin, and a false above a true is the pin itself.
  assert.equal(notError(openConfig('orders', {}, false, sources({ argv: ['--fero.server'], env: { FERO_TOTALS_SERVER: 'false' } }))).server, true)
  assert.equal(notError(openConfig('orders', { server: true }, false, sources({ argv: ['--fero.server=false'] }))).server, false)
})

test('T2: a file\'s keys are read lowercased at every depth, as a flag\'s and a variable\'s are (V4-10)', () => {
  const file = (o: Record<string, unknown>): Made => ({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt(o) } })
  assert.equal(notError(openConfig('Orders', {}, false, sources(file({ Orders: { server: true } })))).server, true)
  assert.equal(notError(openConfig('orders', {}, false, sources(file({ ORDERS: { SERVER: false }, Server: true })))).server, false)
  assert.equal(notError(settings(without('dir'), sources(file({ DIR: '/p' })))).dir, '/p')
  // A name's rung of dir is refused in a file as FERO_ORDERS_DIR is, naming it as written.
  isConfig(openConfig('orders', {}, false, sources(file({ ORDERS: { dir: '/o' } }))), /dir from the project's fero\.opt\.ts .* at ORDERS\.dir, a name's rung/)
  isConfig(settings(BASE, sources(file({ Me: 1 }))), /me from the project's fero\.opt\.ts .* at Me, a layer that may not carry it/)
  // One object with two keys that lowercase the same is config, naming both.
  isConfig(settings(BASE, sources(file({ dir: '/a', DIR: '/b' }))), /the project's fero\.opt\.ts \(\/w\/app\/fero\.opt\.ts\) holds one key twice, as dir and DIR/)
  isConfig(openConfig('totals', {}, false, sources(file({ orders: { server: true }, Orders: { hosts: ['a:1'] } }))), /holds one key twice, as orders and Orders/)
  isConfig(openConfig('orders', {}, false, sources({ files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ orders: { Server: true, server: false } }) } })), /the home folder's fero\.opt\.ts .* holds one key twice, as orders\.Server and orders\.server/)
})

test('T2: a name that can have no rung reads the global rung alone (config-cascade.1)', () => {
  const m: Made = {
    env: { FERO_SERVER: 'true', FERO_ORDERS_2_SERVER: 'false' },
    files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ 'orders-2': { server: false }, hosts: ['g:1'] }) },
  }
  const c = notError(openConfig('orders-2', {}, false, sources(m)))
  assert.equal(c.server, true)
  assert.deepEqual(c.seeds(), { hosts: ['g:1'] })
})

test('T2: a name has a rung when, lowercased, it is letters and digits alone and no key\'s first word (rungOf; config-cascade.1)', () => {
  assert.equal(rungOf('Orders'), 'orders')
  assert.equal(rungOf('orders2'), 'orders2')
  for (const name of ['orders-2', 'my_orders', 'a.b', '', 'öl', 7, null]) assert.equal(rungOf(name), null, String(name))
  // No key holds a group in this build, so at a resource named as a key a rung could change no
  // read (a path that starts with a key is read as that key): the frame's rule, which V4-10 has
  // for keys that hold groups, is held on rungOf itself.
  for (const key of ['server', 'Hosts', 'DIR', 'project', 'me', 'listen', 'copies', 'standbys', 'methods']) assert.equal(rungOf(key), null, key)
  // A key of several words is spelled from its first, so that word is no name's rung either.
  for (const word of ['deliver', 'Link', 'spin', 'write']) assert.equal(rungOf(word), null, word)
})

// ── T3, a key in a wrong layer (`config-cascade.2`) ─────────────────────────────────────────

test('T3: me in a file, and listen, copies, standbys and methods anywhere but the call, are config naming the key and the layer (config-cascade.2)', () => {
  const project = settings(without('me'), sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ me: 1 }) } }))
  isConfig(project, /me from the project's fero\.opt\.ts \(\/w\/app\/fero\.opt\.ts\) at me, a layer that may not carry it/)
  assert.match((project as FeroError).hint, /a flag, the call or a variable/)
  isConfig(settings(without('me'), sources({ files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ me: 1 }) } })), /the home folder's fero\.opt\.ts \(\/h\/fero\.opt\.ts\)/)
  const wrong: [Made, RegExp][] = [
    [{ argv: ['--fero.methods=x'] }, /methods from --fero\.methods, a layer/],
    [{ env: { FERO_LISTEN: 'false' } }, /listen from FERO_LISTEN, a layer/],
    [{ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ copies: 3 }) } }, /copies from the project's fero\.opt\.ts .* at copies, a layer/],
    [{ argv: ['--fero.standbys', '0'] }, /standbys from --fero\.standbys, a layer/],
    [{ env: { FERO_ORDERS_METHODS: 'x' } }, /methods from FERO_ORDERS_METHODS, a layer/],
  ]
  for (const [m, re] of wrong) isConfig(openConfig('orders', {}, false, sources(m)), re)
})

test('T3: a name rung of project, me or dir is config at that name\'s open (config-cascade.2)', () => {
  isConfig(openConfig('orders', {}, false, sources({ env: { FERO_ORDERS_DIR: '/o' } })), /dir from FERO_ORDERS_DIR, a name's rung/)
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--fero.orders.me=1'] })), /me from --fero\.orders\.me, a name's rung/)
  isConfig(openConfig('orders', {}, false, sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ orders: { project: 'x' } }) } })), /project from the project's fero\.opt\.ts .* at orders\.project, a name's rung/)
  // The refusal names the open's resource.
  assert.equal((openConfig('orders', {}, false, sources({ env: { FERO_ORDERS_DIR: '/o' } })) as FeroError).resource, 'orders')
})

test('T3: a lower layer\'s wrong key is refused while a higher rung holds the key (config-cascade.2)', () => {
  const s = sources({ argv: ['--fero.me=1'], files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ me: 2 }) } })
  isConfig(settings(without('me'), s), /me from the home folder's fero\.opt\.ts/)
  isConfig(settings(BASE, s), /me from the home folder's fero\.opt\.ts/)
  // And at an open, a rung of dir in a file while the flag gives server.
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--fero.server'], files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ orders: { dir: '/o' } }) } })), /dir from the home folder's/)
})

// ── T4, a bad value (`config-cascade.2`) ────────────────────────────────────────────────────

test('T4: a bad me, server, hosts, project or dir is config naming the key and the layer (config-cascade.2)', () => {
  const bad: [Record<string, unknown>, Made, RegExp][] = [
    [without('me'), { env: { FERO_ME: 'x' } }, /me "x" from FERO_ME: it must be a whole number/],
    [without('me'), { argv: ['--fero.me=-1'] }, /me "-1" from --fero\.me: it must be a whole number/],
    [without('me'), { env: { FERO_ME: '1.5' } }, /me "1\.5" from FERO_ME/],
    [{ ...BASE, me: 'x' }, {}, /me "x" from the call: it must be a whole number/],
    [{ ...BASE, me: -1 }, {}, /me -1 from the call/],
    [{ ...BASE, hosts: ['a:1', 'b:2'], me: 2 }, {}, /me 2 from the call: it must be a place among the 2 of hosts/],
    [{ ...without('me'), hosts: ['a:1', 'b:2'] }, { env: { FERO_ME: '2' } }, /me 2 from FERO_ME: it must be a place among the 2 of hosts/],
    [{ ...BASE, hosts: [] }, {}, /hosts \[\] from the call: it must be a list of addresses, not empty/],
    [without('hosts'), { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ hosts: [] }) } }, /hosts \[\] from the project's fero\.opt\.ts/],
    [without('hosts'), { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ hosts: ['a:1', ''] }) } }, /each address must be text, not empty/],
    [without('hosts'), { files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ hosts: ['a:1', 2] }) } }, /hosts \["a:1",2\] from the home folder's/],
    [{ ...BASE, hosts: 'a:1' }, {}, /hosts "a:1" from the call: it must be a list/],
    [without('project'), { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ project: 5 }) } }, /project 5 from the project's fero\.opt\.ts .* it must be text, not empty/],
    [{ ...BASE, project: 5 }, {}, /project 5 from the call/],
    [{ ...BASE, project: '' }, {}, /project "" from the call: it must be text, not empty/],
    [without('dir'), { files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ dir: true }) } }, /dir true from the home folder's/],
  ]
  for (const [call, m, re] of bad) isConfig(settings(call, sources(m)), re)
  isConfig(openConfig('orders', {}, false, sources({ env: { FERO_SERVER: 'yes' } })), /server "yes" from FERO_SERVER: it must be true or false/)
  isConfig(openConfig('orders', {}, false, sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ orders: { server: 1 } }) } })), /server 1 from the project's fero\.opt\.ts .* at orders\.server/)
  isConfig((openConfig('orders', {}, false, sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ hosts: [''] }) } })) as OpenConfig).seeds(), /hosts \[""\] from the project's/)
  // The values a flag or a variable spells: digits, true, false, 1 and 0, a list at commas.
  const ok = notError(settings({}, sources({ env: { FERO_PROJECT: ' shop ', FERO_HOSTS: 'a:1, b:2,', FERO_ME: '1', FERO_DIR: '/d' } })))
  assert.deepEqual(ok, { project: 'shop', hosts: ['a:1', 'b:2'], me: 1, dir: '/d' })
  assert.equal(notError(openConfig('orders', {}, false, sources({ env: { FERO_SERVER: '1' } }))).server, true)
  assert.equal(notError(openConfig('orders', {}, false, sources({ env: { FERO_SERVER: '0' } }))).server, false)
})

test('T4: a file\'s text is no flag\'s: server must be true or false and hosts a list there (config-cascade.2; 5.7 pick 7)', () => {
  const file = (o: Record<string, unknown>): Made => ({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt(o) } })
  for (const v of ['true', '1', 'false', '0']) {
    isConfig(openConfig('orders', {}, false, sources(file({ server: v }))), new RegExp(`server "${v}" from the project's fero\\.opt\\.ts .* at server: in a file it must be true or false`))
  }
  isConfig(openConfig('orders', {}, false, sources(file({ orders: { server: 'true' } }))), /at orders\.server: in a file it must be true or false/)
  isConfig((openConfig('orders', {}, false, sources(file({ hosts: 'a:1,b:2' }))) as OpenConfig).seeds(), /hosts "a:1,b:2" from the project's fero\.opt\.ts .* in a file it must be a list of addresses/)
  isConfig(settings(without('hosts'), sources({ files: { '/w/app/package.json': '{}', [HOME_FILE]: opt({ hosts: 'a:1' }) } })), /hosts "a:1" from the home folder's .* in a file it must be a list/)
  // The same texts from a flag or a variable, and true, false and a list in a file, are read.
  assert.equal(notError(openConfig('orders', {}, false, sources({ argv: ['--fero.server=1'] }))).server, true)
  assert.equal(notError(openConfig('orders', {}, false, sources(file({ server: false })))).server, false)
  assert.deepEqual((notError(openConfig('orders', {}, false, sources(file({ hosts: ['a:1', 'b:2'] })))) as OpenConfig).seeds(), { hosts: ['a:1', 'b:2'] })
})

test('T4: an empty text is no value, and the look goes on down (config-cascade.2)', () => {
  const files = { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ dir: '/p', hosts: HOSTS }) }
  const got = notError(settings({ project: 'shop', me: 0 }, sources({ argv: ['--fero.dir='], env: { FERO_DIR: '', FERO_HOSTS: ' , ' }, files })))
  assert.equal(got.dir, '/p')
  assert.deepEqual(got.hosts, HOSTS)
  isConfig(settings(without('dir'), sources({ env: { FERO_DIR: '  ' } })), /no dir/)
})

test('T4: a server starts with hosts, me and dir, or with none of them, in its folder; some of them is config naming the rest (config-cascade.2; CONFIG pick 18)', () => {
  assert.deepEqual(notError(settings(BASE, sources())), BASE)
  isConfig(settings(without('dir'), sources()), /no dir, beside hosts from the call and me from the call/)
  isConfig(settings({}, sources({ env: { FERO_ME: '0' } })), /no hosts and no dir, beside me from FERO_ME/)
  const at = { files: folder('/w/shop'), cwd: '/w/shop' }
  const own = notError(projectOf(undefined, sources(at)))
  assert.deepEqual(notError(settings({}, sources(at))), { project: own, run: undefined, home: { folder: '/w/shop', project: own } })
  assert.deepEqual(notError(settings({ project: 'acme', spin: { us: 0 } }, sources({ ...at, env: { FERO_RUN: 'b', FERO_RENDEZVOUS: '127.0.0.1:9' } }))),
    { project: 'acme', run: 'b', 'spin.us': 0, rendezvous: '127.0.0.1:9', home: { folder: '/w/shop', project: own } }, 'the project without its run, which the folder settles')
  isConfig(settings({}, sources({ files: {} })), /no hosts, me or dir, and no package\.json here or above/)
  isConfig(settings({}, sources({ ...at, env: { FERO_CONFIG: 'off' } })), /no hosts, no me and no dir/)
})

test('T4: outside() names the first key of a call that is none of those it may hold, looking under a key\'s first words (5.7 pick 3)', () => {
  assert.equal(outside({ ...BASE, deliver: { wait: { ms: 2 } }, 'spin.us': 0, rendezvous: undefined }, PROCESS_KEYS), undefined)
  assert.equal(outside({ ...BASE, listen: true }, PROCESS_KEYS), 'listen')
  assert.equal(outside({ run: 'x' }, PROCESS_KEYS), 'run')
  assert.equal(outside({ deliver: { wiat: { ms: 2 } } }, PROCESS_KEYS), 'deliver.wiat')
  assert.equal(outside({ spin: 5 }, PROCESS_KEYS), 'spin')
})

test('T4: a server reads rendezvous, one ip:port, from any layer; none is no directory (5.7)', () => {
  const r = '127.0.0.1:3376'
  assert.deepEqual(notError(settings({ ...BASE, rendezvous: r }, sources())), { ...BASE, rendezvous: r })
  assert.deepEqual(notError(settings(BASE, sources({ env: { FERO_RENDEZVOUS: ' [::1]:3376 ' } }))), { ...BASE, rendezvous: '[::1]:3376' })
  const file = { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ rendezvous: r }) } }
  assert.deepEqual(notError(settings(BASE, sources(file))), { ...BASE, rendezvous: r })
  assert.equal('rendezvous' in notError(settings(BASE, sources())), false)
  for (const bad of ['localhost:3376', '127.0.0.1', '', 3376, '127.0.0.1:99999', '999.1.1.1:7', '010.0.0.1:7', '[12345::1]:7', '[::1::2]:7']) {
    isConfig(settings({ ...BASE, rendezvous: bad }, sources()), /rendezvous .* from the call: it must be one address, ip:port/)
  }
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--fero.orders.rendezvous=127.0.0.1:1'] })), /rendezvous/)
})

test('T4: a server reads the keys that tune it from any layer, each in its range; none is the shell\'s own (CONFIG, "When a number is a key")', () => {
  assert.deepEqual(notError(settings({ ...BASE, deliver: { wait: { ms: 2 } }, link: { threads: 1 }, spin: { us: 0 }, write: { grant: 1 } }, sources())),
    { ...BASE, 'deliver.wait.ms': 2, 'link.threads': 1, 'spin.us': 0, 'write.grant': 1 })
  // A flag dotted, a variable at `_`, a file nested or dotted; the flag over the variable over the file.
  const file = { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ deliver: { wait: { ms: 7 } }, 'link.threads': 4, spin: { us: 9 }, 'write.grant': 512 }) } }
  assert.deepEqual(notError(settings(BASE, sources(file))), { ...BASE, 'deliver.wait.ms': 7, 'link.threads': 4, 'spin.us': 9, 'write.grant': 512 })
  const env = { FERO_DELIVER_WAIT_MS: '0', FERO_LINK_THREADS: '2', FERO_SPIN_US: '1000', FERO_WRITE_GRANT: '64' }
  assert.deepEqual(notError(settings(BASE, sources({ ...file, env }))), { ...BASE, 'deliver.wait.ms': 0, 'link.threads': 2, 'spin.us': 1000, 'write.grant': 64 })
  assert.deepEqual(notError(settings(BASE, sources({ ...file, env, argv: ['--fero.deliver.wait.ms=1000', '--FERO.Spin.US', '5', '--fero.write.grant=300'] }))),
    { ...BASE, 'deliver.wait.ms': 1000, 'link.threads': 2, 'spin.us': 5, 'write.grant': 300 })
  const none = notError(settings(BASE, sources()))
  for (const key of ['deliver.wait.ms', 'link.threads', 'spin.us', 'write.grant']) assert.equal(key in none, false, key)
  // Each value in its range, a whole number; text only in a flag or a variable.
  for (const [k, v] of [['deliver.wait.ms', 1001], ['deliver.wait.ms', -1], ['deliver.wait.ms', 2.5], ['spin.us', 1001], ['spin.us', '5'], ['link.threads', 3], ['link.threads', 0], ['write.grant', 0], ['write.grant', 513], ['write.grant', 2.5], ['write.grant', '5']] as const) {
    const [a, b] = k.split('.') as [string, string]
    const call = k === 'deliver.wait.ms' ? { deliver: { wait: { ms: v } } } : { [a]: { [b]: v } }
    isConfig(settings({ ...BASE, ...call }, sources()), new RegExp(`${k.replaceAll('.', '\\.')} .* from the call: it must be`))
  }
  isConfig(settings(BASE, sources({ env: { FERO_DELIVER_WAIT_MS: '5ms' } })), /deliver\.wait\.ms "5ms" from FERO_DELIVER_WAIT_MS/)
  isConfig(settings(BASE, sources({ argv: ['--fero.link.threads=3'] })), /link\.threads "3" from --fero\.link\.threads: it must be 1, 2 or 4/)
  isConfig(settings(BASE, sources({ env: { FERO_WRITE_GRANT: '0' } })), /write\.grant "0" from FERO_WRITE_GRANT: it must be a whole number of writes from 1 to 512/)
  // A process's key: no name rung, in any spelling, met at the open of that name.
  isConfig(openConfig('shop', {}, false, sources({ argv: ['--fero.shop.deliver.wait.ms=2'] })), /deliver\.wait\.ms from --fero\.shop\.deliver\.wait\.ms, a name's rung/)
  isConfig(openConfig('shop', {}, false, sources({ env: { FERO_SHOP_SPIN_US: '0' } })), /spin\.us from FERO_SHOP_SPIN_US, a name's rung/)
  // A name under a key, a key's words cut short or misspelled, and an object the call does not take.
  isConfig(settings(BASE, sources({ argv: ['--fero.deliver.wait.ms.x=2'] })), /a longer name under the key deliver\.wait\.ms/)
  isConfig(settings(BASE, sources({ argv: ['--fero.deliver.wait=2'] })), /the unknown option --fero\.deliver\.wait/)
  const typo = settings(BASE, sources({ env: { FERO_DELIVER_WIAT_MS: '2' } }))
  isConfig(typo, /the unknown option FERO_DELIVER_WIAT_MS/)
  assert.match((typo as FeroError).hint, /did you mean deliver\.wait\.ms\?/)
  // A file that spells one name twice, nested and dotted.
  const twice = { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ spin: { us: 1 }, 'spin.us': 2 }) } }
  isConfig(settings(BASE, sources(twice)), /holds one key twice, as spin\.us and spin\.us/)
})

test('T4: memory is the process\'s, for a server and for a client, from any layer: a size from 128MB, in bytes (spec/MEMORY.md pick 10)', () => {
  const client = (call: Record<string, unknown>, m: Made = {}): unknown => notError(openConfig('orders', call, false, sources(m)) as OpenConfig).memory()
  const file = { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ memory: '4GB' }) } }
  for (const [call, m, want] of [
    [{}, file, 2 ** 32], [{}, { ...file, env: { FERO_MEMORY: '128MB' } }, 2 ** 27], [{ memory: '1.5GB' }, { ...file, env: { FERO_MEMORY: '128MB' } }, 1.5 * 2 ** 30],
    [{ memory: '1GB' }, { argv: ['--fero.memory=2GB'] }, 2 ** 31],
  ] as [Record<string, unknown>, Made, number][]) {
    assert.equal(client(call, m), want)
    assert.deepEqual(notError(settings({ ...BASE, ...call }, sources(m))), { ...BASE, memory: want })
  }
  assert.equal(client({}), null)
  assert.equal('memory' in notError(settings(BASE, sources())), false)
  for (const bad of ['127MB', '2', 2 ** 31, 'all', -1]) {
    isConfig(client({ memory: bad }), /memory .* from the call: it must be a size from 128MB/)
    isConfig(settings({ ...BASE, memory: bad }, sources()), /memory .* from the call: it must be a size from 128MB/)
  }
  isConfig(openConfig('orders', {}, false, sources({ env: { FERO_ORDERS_MEMORY: '1GB' } })), /memory from FERO_ORDERS_MEMORY, a name's rung/)
})

test('T4: a client\'s open reads linger.ms and connect.wait from every layer and the name rung, each in its range; the call\'s own the client reads (spec/READS.md pick 15; 7.3 item 46)', () => {
  const keys = (name: string, call: Record<string, unknown>, s: Sources): unknown => {
    const c = openConfig(name, call, false, s)
    return c instanceof FeroError ? c : c.keys()
  }
  assert.deepEqual(notError(keys('orders', {}, sources())), {}, 'none: the client\'s defaults')
  assert.deepEqual(notError(keys('orders', { linger: { ms: 5 }, connect: { wait: '2s' } }, sources())), {}, 'the call\'s: the client reads them')
  assert.deepEqual(notError(keys('orders', {}, sources({ env: { FERO_LINGER_MS: '0', FERO_CONNECT_WAIT: '2s' } }))), { linger: { ms: 0 }, connect: { wait: 2000 } })
  const file = { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ linger: { ms: 250 }, 'connect.wait': 30_000, orders: { linger: { ms: 7 } } }) } }
  assert.deepEqual(notError(keys('items', {}, sources(file))), { linger: { ms: 250 }, connect: { wait: 30_000 } }, 'a file, nested and dotted')
  assert.deepEqual(notError(keys('orders', {}, sources(file))), { linger: { ms: 7 }, connect: { wait: 30_000 } }, 'the name rung first')
  assert.deepEqual(notError(keys('orders', { linger: { ms: 9 } }, sources({ ...file, argv: ['--fero.orders.linger.ms=60000', '--fero.connect.wait', '10m'] }))),
    { linger: { ms: 60_000 }, connect: { wait: 600_000 } }, 'a flag over the call over the file')
  assert.deepEqual(notError(keys('orders', { linger: { ms: 9 } }, sources(file))), { connect: { wait: 30_000 } }, 'the call over the file: the client reads its linger')
  for (const [env, said] of [
    [{ FERO_LINGER_MS: '60001' }, /linger\.ms "60001" from FERO_LINGER_MS: it must be a whole number of milliseconds from 0 to 60000/],
    [{ FERO_LINGER_MS: '5ms' }, /linger\.ms "5ms" from FERO_LINGER_MS/],
    [{ FERO_CONNECT_WAIT: '500' }, /connect\.wait "500" from FERO_CONNECT_WAIT: it must be a Duration from 100 ms to 10 minutes/],
    [{ FERO_CONNECT_WAIT: '11m' }, /connect\.wait "11m" from FERO_CONNECT_WAIT/],
  ] as const) isConfig(keys('orders', {}, sources({ env })), said)
  const bad = (o: Record<string, unknown>): Sources => sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt(o) } })
  isConfig(keys('orders', {}, bad({ linger: { ms: '5' } })), /linger\.ms "5" from the project.s fero\.opt\.ts .* it must be a whole number/)
  isConfig(keys('orders', {}, bad({ connect: { wait: 50 } })), /connect\.wait 50 from the project.s fero\.opt\.ts .* it must be a Duration/)
  isConfig(keys('orders', {}, sources({ argv: ['--fero.linger=5'] })), /the unknown option --fero\.linger/)
})

// ── T5, unknown names (`config-cascade.2`) ──────────────────────────────────────────────────

test('T5: an unknown name in a flag, a variable or a file is config naming it, with the nearest key (config-cascade.2)', () => {
  const atServer = (m: Made): unknown => settings(BASE, sources(m))
  const atOrders = (m: Made): unknown => openConfig('orders', {}, false, sources(m))
  const unknown: [(m: Made) => unknown, Made, RegExp, string | null][] = [
    [atServer, { env: { FERO_DIRR: '/d' } }, /the unknown option FERO_DIRR/, 'dir'],
    [atServer, { argv: ['--fero.porject=shop'] }, /the unknown option --fero\.porject/, 'project'],
    [atOrders, { files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ sever: true }) } }, /the unknown option the project's fero\.opt\.ts .* at sever/, 'server'],
    [atServer, { argv: ['--fero'] }, /the unknown option --fero/, null],
    [atServer, { env: { FERO_X: '1' } }, /the unknown option FERO_X/, null],
    // At orders' open, its rung is judged: an unknown key on it is refused.
    [atOrders, { env: { FERO_ORDERS_PORT: '1' } }, /the unknown option FERO_ORDERS_PORT/, null],
    [atOrders, { argv: ['--fero.orders.hots=a:1'] }, /the unknown option --fero\.orders\.hots/, 'hosts'],
  ]
  for (const [at, m, re, near] of unknown) {
    const e = at(m)
    isConfig(e, re)
    if (near !== null) assert.match((e as FeroError).hint, new RegExp(`did you mean ${near}\\?`))
    else assert.doesNotMatch((e as FeroError).hint, /did you mean/)
  }
  isConfig(settings(BASE, sources({ env: { FERO_DIR_OLD: '/d' } })), /FERO_DIR_OLD, a longer name under the key dir/)
  isConfig(settings(BASE, sources({ argv: ['--fero.dir.old=/d'] })), /--fero\.dir\.old, a longer name under the key dir/)
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--fero.orders.server.x'] })), /--fero\.orders\.server\.x, a longer name under the key server/)
  // A flag with an empty word in its name is no key's (V4-10 reads none such).
  isConfig(settings(BASE, sources({ argv: ['--fero..dir=/x'] })), /the unknown option --fero\.\.dir/)
  isConfig(settings(BASE, sources({ argv: ['--fero.dir.=/x'] })), /the unknown option --fero\.dir\./)
  isConfig(openConfig('totals', {}, false, sources({ argv: ['--fero.orders..server'] })), /the unknown option --fero\.orders\.\.server/)
})

test('T5: a flag is read in any case of its prefix and words, and a repeated flag is a list, which hosts flattens and other keys refuse (V4-10; config-cascade.2)', () => {
  // --FERO.dir, --Fero.dir and --fero.DIR are --fero.dir.
  for (const flag of ['--FERO.dir=/x', '--Fero.dir=/x', '--fero.DIR=/x']) assert.equal(notError(settings(without('dir'), sources({ argv: [flag] }))).dir, '/x', flag)
  assert.equal(notError(openConfig('orders', {}, false, sources({ argv: ['--FERO.Orders.SERVER=false'] }))).server, false)
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--FERO.dirr=/x'] })), /the unknown option --FERO\.dirr/)
  // A repeated flag: hosts flattens it, at commas too.
  const hosts = ['--fero.hosts', 'a:1', '--fero.hosts=b:2,c:3', '--FERO.HOSTS=d:4']
  assert.deepEqual(notError(settings({ project: 'shop', me: 0, dir: '/d' }, sources({ argv: hosts }))).hosts, ['a:1', 'b:2', 'c:3', 'd:4'])
  assert.deepEqual((notError(openConfig('orders', {}, false, sources({ argv: ['--fero.orders.hosts=o:1', '--fero.orders.hosts=o:2'] }))) as OpenConfig).seeds(), { hosts: ['o:1', 'o:2'] })
  // Any other key takes one value: a list from a repeated flag is a bad value, naming it.
  isConfig(settings(BASE, sources({ argv: ['--fero.dir=/a', '--fero.dir=/b'] })), /dir \["\/a","\/b"\] from --fero\.dir: a flag given more than once gives a list, and dir takes one value/)
  isConfig(settings(BASE, sources({ argv: ['--fero.dir=/a', '--fero.DIR=/b'] })), /dir \["\/a","\/b"\] from --fero\.dir: a flag given more than once/)
  isConfig(settings(without('me'), sources({ argv: ['--fero.me=0', '--fero.me', '1'] })), /me \["0","1"\] from --fero\.me: a flag given more than once/)
  isConfig(openConfig('orders', {}, false, sources({ argv: ['--fero.server', '--fero.server'] })), /server \[true,true\] from --fero\.server: a flag given more than once/)
})

test('T5: another resource\'s rung is not this entry\'s to judge (config-cascade.2)', () => {
  const m: Made = { env: { FERO_TOTALS_SERVR: 'x', FERO_TOTALS_DIR: '/t' } }
  assert.deepEqual(notError(settings(BASE, sources(m))), BASE)
  assert.equal(notError(openConfig('orders', {}, false, sources(m))).server, undefined)
  isConfig(openConfig('totals', {}, false, sources(m)), /FERO_TOTALS_DIR|FERO_TOTALS_SERVR/)
})

test('T5: the variables that are not config are neither refused nor read (5.7 pick 10)', () => {
  const env = { FERO_ADDON: '/x.so', FERO_SOLO: '/x.wasm', FERO_WASM: '/x.wasm', FERO_GUARD: '/g', FERO_TYPES: '/t', FERO_SPEC_DIR: '/s', FERO_SLOTS: '4', FERO_BARE_LEAD: '1', FERO_BARE_LISTEN: '1', FERO_BARE_FLUSH_MS: '5', FERO_PINS_STEPS: '1', NOT_FERO: 'x' }
  assert.deepEqual(notError(settings(BASE, sources({ env }))), BASE)
  assert.equal(notError(openConfig('orders', {}, false, sources({ env }))).server, undefined)
})

test('T5: the variables that are not config go by their exact names, so a resource named bare, pins or spec keeps its rung (5.7 pick 10)', () => {
  // FERO_BARE_SERVER and FERO_PINS_HOSTS are no switch: they are bare's and pins' rungs.
  assert.equal(notError(openConfig('bare', {}, false, sources({ env: { FERO_BARE_SERVER: 'false', FERO_SERVER: 'false' } }))).server, false)
  assert.equal(notError(openConfig('bare', {}, false, sources({ env: { FERO_BARE_SERVER: 'true' } }))).server, true)
  assert.deepEqual((notError(openConfig('pins', {}, false, sources({ env: { FERO_PINS_HOSTS: 'p:1' } }))) as OpenConfig).seeds(), { hosts: ['p:1'] })
  // At the open of the resource a switch's first word names, the switch is that resource's rung,
  // judged as any other: FERO_SPEC_DIR is spec's dir, and FERO_BARE_LEAD bare's unknown key.
  isConfig(openConfig('spec', {}, false, sources({ env: { FERO_SPEC_DIR: '/s' } })), /dir from FERO_SPEC_DIR, a name's rung/)
  isConfig(openConfig('bare', {}, false, sources({ env: { FERO_BARE_LEAD: '1' } })), /the unknown option FERO_BARE_LEAD/)
  isConfig(openConfig('bare', {}, false, sources({ env: { FERO_BARE_LISTEN: '1' } })), /listen from FERO_BARE_LISTEN, a layer that may not carry it/)
  // Elsewhere each is passed over, and so is bare's rung at another resource's open.
  assert.equal(notError(openConfig('orders', {}, false, sources({ env: { FERO_SPEC_DIR: '/s', FERO_BARE_LEAD: '1', FERO_BARE_SERVER: 'x' } }))).server, undefined)
})

test('T5: every switch the shell\'s test binaries and the timed runs read is on the list of variables that are not config', () => {
  const names = new Set<string>()
  const walk = (dir: string): string[] => fs.readdirSync(dir, { withFileTypes: true }).flatMap((d) => {
    if (d.name === 'target' || d.name === 'node_modules' || d.name === 'results') return []
    const p = path.join(dir, d.name)
    return d.isDirectory() ? walk(p) : /\.(rs|sh|ts|mjs|py)$/.test(d.name) ? [p] : []
  })
  for (const f of [...walk(path.join(repo, 'crates')), ...walk(path.join(repo, 'perf'))]) {
    for (const m of fs.readFileSync(f, 'utf8').matchAll(/\bFERO_(?:BARE|PINS)_[A-Z0-9]+(?:_[A-Z0-9]+)*\b/g)) names.add(m[0])
  }
  assert.ok(names.has('FERO_BARE_LEAD') && names.has('FERO_PINS_STEPS'), 'the walk found the switches')
  assert.deepEqual([...names].filter((n) => !NOT_CONFIG.has(n)).sort(), [], 'switches missing from NOT_CONFIG')
  for (const n of ['FERO_ADDON', 'FERO_SOLO', 'FERO_WASM', 'FERO_GUARD', 'FERO_TYPES', 'FERO_SPEC_DIR', 'FERO_SLOTS']) assert.ok(NOT_CONFIG.has(n), n)
})

test('T5: FERO_CONFIG=off reads the call alone, with no flag, variable or file read; on, empty or unset reads the layers; any other value is config (V4-10)', () => {
  // Sources that throw on any read but FERO_CONFIG's: off must read none of them.
  const untouched = (mode: string): Sources => ({
    get argv(): string[] { throw new Error('planted: the flags were read') },
    env: new Proxy({ FERO_CONFIG: mode } as Record<string, string>, { ownKeys: () => { throw new Error('planted: the variables were listed') } }),
    cwd: '/w/app',
    real: (f) => f,
    home: '/h',
    read: () => { throw new Error('planted: a file was read') },
  })
  for (const mode of ['off', ' OFF ', 'Off']) {
    assert.equal(notError(openConfig('orders', {}, false, untouched(mode))).server, undefined, mode)
    assert.deepEqual(notError(settings(BASE, untouched(mode))), BASE, mode)
    assert.equal(notError(projectOf('shop', untouched(mode))), 'shop', mode)
  }
  isConfig(settings(without('dir'), sources({ env: { FERO_CONFIG: 'off', FERO_DIR: '/e' } })), /no dir/)
  // on, empty or unset: the layers, and FERO_CONFIG is no unknown option.
  for (const mode of ['on', ' On ', '']) {
    assert.equal(notError(openConfig('orders', {}, false, sources({ env: { FERO_CONFIG: mode, FERO_SERVER: 'true' } }))).server, true, JSON.stringify(mode))
    assert.equal(notError(settings(without('dir'), sources({ env: { FERO_CONFIG: mode, FERO_DIR: '/e' } }))).dir, '/e')
  }
  const bad = openConfig('orders', {}, false, sources({ env: { FERO_CONFIG: 'no', FERO_SERVER: 'true' } }))
  isConfig(bad, /FERO_CONFIG "no": it is off \(the call alone\), on, or unset/)
  assert.match((bad as FeroError).hint, /FERO_CONFIG=off/)
  isConfig(settings(BASE, sources({ env: { FERO_CONFIG: '0' } })), /FERO_CONFIG "0"/)
})

// ── T6, the files (pick 4) ──────────────────────────────────────────────────────────────────

test('T6: a good file, with comments, both quotes, escapes, a last comma and nested rungs, is read as data', () => {
  const text = [
    '// the project\'s options',
    '/* a block',
    '   comment */',
    'export default {',
    '  project: \'shop\', // a comment after a value',
    '  "dir": "/d\\u0041\\n\\t\\\\\\"\\\'",',
    '  hosts: [\'a:1\', "b:2",],',
    '  \'orders\': { server: true, hosts: [\'o:1\'], },',
    '  n: -1.5e2, t: true, f: false, z: null, o: {},',
    '};',
    '',
  ].join('\n')
  const got = readOpt(text)
  assert.ok('value' in got, JSON.stringify(got))
  assert.deepEqual(JSON.parse(JSON.stringify(got.value)), {
    project: 'shop', dir: '/dA\n\t\\"\'', hosts: ['a:1', 'b:2'], orders: { server: true, hosts: ['o:1'] }, n: -150, t: true, f: false, z: null, o: {},
  })
  assert.equal(Object.getPrototypeOf(got.value), null, 'no prototype a file could reach')
  assert.ok('value' in readOpt('export default {}'))
  assert.ok('value' in readOpt('export   default{a:1}   ;  // end'))
  // A file with CRLF line ends, and an escape \0 that no digit follows, read as a module reads them.
  const crlf = readOpt('export default {\r\n  dir: "a\\0b",\r\n}\r\n')
  assert.ok('value' in crlf, JSON.stringify(crlf))
  assert.equal(crlf.value['dir'], 'a\0b')
})

test('T6: each wrong form is refused, naming its line', () => {
  const wrong: [string, number, RegExp][] = [
    ['const x = 1\nexport default {}', 1, /text before export default/],
    ['export default {\n  dir: f(),\n}', 2, /the name f, which is code/],
    ['export default {\n\n  dir: `x`,\n}', 3, /a template text/],
    ['export default {\n  ...o,\n}', 2, /a spread/],
    ['export default {\n  hosts: [...o],\n}', 2, /a spread/],
    ['export default { dir: here }', 1, /the name here, which is code/],
    ['export default {}\n{}', 2, /text after the object/],
    ['module.exports = {}', 1, /text before export default/],
    ['export const x = {}', 1, /export with no default/],
    ['export default [1]', 1, /a default that is not one object/],
    ['export default {\n  dir: \'a\',\n  dir: \'b\',\n}', 3, /the key dir twice/],
    ['export default {};\nfoo()', 2, /text after the object/],
    ['export default { dir: \'a\nb\' }', 1, /a text that does not end on its line/],
    ['export default { a: 1 /* open', 1, /a comment that does not end/],
    ['export default { a: 1 b: 2 }', 1, /not split by commas/],
    ['export default { a: 0x10 }', 1, /not a value/],
    ['export default { a: "\\x41" }', 1, /an escape that is not data/],
    ['', 1, /text before export default, or none/],
    [`export default ${'{a:'.repeat(70)}1${'}'.repeat(70)}`, 1, /nested too deep/],
    // A module reads each of these otherwise, or not at all.
    ['export default {\n  dir: "a\rb",\n}', 2, /a text that does not end on its line/],
    ['export default { dir: \'a\rb\' }', 1, /a text that does not end on its line/],
    ['export default {\n\n  dir: "\\01",\n}', 3, /an escape \\0 followed by a digit, which a module refuses/],
    ['export default { dir: "\\00" }', 1, /an escape \\0 followed by a digit/],
    ['export default {\n  __proto__: { polluted: 1 },\n}', 2, /the key __proto__, which a module reads as the object's prototype/],
    ['export default { "__proto__": 1 }', 1, /the key __proto__/],
    ['export default { a: {\n  \'__proto__\': [] } }', 2, /the key __proto__/],
    ['export default { "__\\u0070roto__": 1 }', 1, /the key __proto__/],
  ]
  for (const [text, line, re] of wrong) {
    const got = readOpt(text)
    assert.ok('line' in got, `read as data: ${text}`)
    assert.equal(got.line, line, text)
    assert.match(got.what, re, text)
  }
  // Through an entry, the refusal names the file and the line.
  const e = settings(BASE, sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: 'export default {\n  dir: process.env.X,\n}' } }))
  isConfig(e, /the project's fero\.opt\.ts \(\/w\/app\/fero\.opt\.ts\) is not data at line 2: the name process/)
  assert.match((e as FeroError).hint, /never runs it/)
  isConfig(settings(BASE, sources({ files: { '/w/app/package.json': '{}', [HOME_FILE]: '<unreadable>' } })), /the home folder's fero\.opt\.ts \(\/h\/fero\.opt\.ts\) could not be read/)
})

test('T6: the project\'s file is the one beside the nearest package.json, and none is read without one', () => {
  const deep = { cwd: '/w/app/src/deep' }
  const at = (files: Record<string, string>): Sources => sources({ ...deep, files })
  // The nearest package.json is /w/app's: its file is read, one beside the working folder is not.
  const a = settings(without('dir'), at({ '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ dir: '/p' }), '/w/app/src/deep/fero.opt.ts': opt({ dir: '/no' }) }))
  assert.equal(notError(a).dir, '/p')
  // A nearer package.json shadows it.
  const b = settings(without('dir'), at({ '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ dir: '/p' }), '/w/app/src/package.json': '{}', '/w/app/src/fero.opt.ts': opt({ dir: '/src' }) }))
  assert.equal(notError(b).dir, '/src')
  // No package.json: no project's file, and the home folder's is still read.
  const c = settings(without('dir'), at({ '/w/app/src/deep/fero.opt.ts': opt({ dir: '/no' }), '/fero.opt.ts': opt({ dir: '/root' }) }))
  isConfig(c, /no dir/)
  assert.equal(notError(settings(without('dir'), at({ [HOME_FILE]: opt({ dir: '/h' }) }))).dir, '/h')
  // No working folder or no home folder: those files are not looked for.
  assert.equal(notError(settings(without('dir'), sources({ cwd: null, files: { [HOME_FILE]: opt({ dir: '/h' }) } }))).dir, '/h')
  isConfig(settings(without('dir'), sources({ home: null, files: { [HOME_FILE]: opt({ dir: '/h' }) } })), /no dir/)
  // A home folder that is the project's folder: its file is read once, as the project's.
  const same = sources({ home: '/w/app', files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ dir: '/p' }) } })
  assert.equal(notError(settings(without('dir'), same)).dir, '/p')
})

/** A folder with a package.json, and what else is in it. */
const folder = (at: string, more: Record<string, string> = {}): Record<string, string> => ({ [`${at}/package.json`]: '{"main":"server.ts"}', ...more })
/** The file that keeps a folder's project, made when it was at `was`. */
const keeps = (at: string, project: string, was: string): Record<string, string> => ({ [`${at}/.fero/project.json`]: JSON.stringify({ project, folder: was }) })

test('T6: project\'s default is the folder of the nearest package.json, and no two folders share one (cli/DESIGN.md 2.2)', () => {
  const at = (cwd: string, files: Record<string, string>, more: Made = {}): string => notError(projectOf(undefined, sources({ ...more, cwd, files: { ...files, ...more.files } })))
  const shop = at('/w/shop', folder('/w/shop'))
  assert.match(shop, /^shop-[0-9a-f]{8}$/)
  assert.equal(at('/w/shop/src/deep', folder('/w/shop')), shop, 'from a folder below')
  assert.equal(notError(settings(without('project'), sources({ cwd: '/w/shop', files: folder('/w/shop') }))).project, shop)
  assert.notEqual(at('/x/shop', folder('/x/shop')), shop, 'another checkout')
  assert.match(at('/w/@My  App!', folder('/w/@My  App!')), /^my-app-[0-9a-f]{8}$/)
  assert.match(at('/w/日本', folder('/w/日本')), /^app-[0-9a-f]{8}$/)
  // Each layer wins over it, the home folder's file too.
  assert.equal(at('/w/shop', folder('/w/shop'), { env: { FERO_PROJECT: 'said' } }), 'said')
  assert.equal(at('/w/shop', folder('/w/shop'), { files: { [HOME_FILE]: opt({ project: 'home' }) } }), 'home')
  assert.equal(notError(projectOf('called', sources({ cwd: '/w/shop', files: folder('/w/shop') }))), 'called')
  // No package.json, and the call alone: there is no default.
  isConfig(projectOf(undefined, sources({ files: {} })), /no project/)
  isConfig(projectOf(undefined, sources({ cwd: '/w/shop', files: folder('/w/shop'), env: { FERO_CONFIG: 'off' } })), /no project/)
})

test('T6: a folder that moved keeps the project of its rows, and a copied one does not (cli/DESIGN.md 2.2)', () => {
  const at = (files: Record<string, string>): string => notError(projectOf(undefined, sources({ cwd: '/w/new', files: { ...folder('/w/new'), ...files } })))
  const own = at({})
  assert.equal(at(keeps('/w/new', 'shop-1', '/w/new')), 'shop-1')
  assert.equal(at(keeps('/w/new', 'shop-1', '/w/old')), 'shop-1', 'moved: nothing is left where it was')
  assert.equal(at({ ...keeps('/w/new', 'shop-1', '/w/old'), ...keeps('/w/old', 'shop-2', '/w/old') }), 'shop-1', 'moved: another project is there now')
  assert.equal(at({ ...keeps('/w/new', 'shop-1', '/w/old'), ...keeps('/w/old', 'shop-1', '/w/old') }), own, 'copied')
  for (const bad of ['', '{', '[]', '{"project":3,"folder":"/w/new"}', '{"project":"x"}', '{"project":"../x","folder":"/w/new"}', '<unreadable>']) assert.equal(at({ '/w/new/.fero/project.json': bad }), own, bad)
})

test('T6: a run adds its name to the project, whatever layer that came from (cli/DESIGN.md 2.2)', () => {
  const s = (m: Made = {}): Sources => sources({ ...m, env: { FERO_RUN: 'try-2', ...m.env } })
  assert.equal(notError(projectOf('shop', s())), 'shop@try-2')
  assert.equal(notError(projectOf(undefined, s({ env: { FERO_PROJECT: 'acme' } }))), 'acme@try-2')
  assert.match(notError(projectOf(undefined, s())), /^app-[0-9a-f]{8}@try-2$/)
  assert.equal(notError(settings({ ...without('project'), project: 'shop' }, s())).project, 'shop@try-2')
  assert.equal(notError(projectOf('shop', s({ argv: ['--fero.run=b'] }))), 'shop@b', 'a flag first')
  assert.equal(notError(projectOf('shop', s({ env: { FERO_RUN: '' } }))), 'shop', 'an empty one is none')
  for (const bad of ['a/b', '..', '.x', '-x']) isConfig(projectOf('shop', s({ env: { FERO_RUN: bad } })), /run "[^"]*" from .*letters, digits, dots and dashes/)
  isConfig(projectOf('shop', sources({ files: { '/w/app/package.json': '{}', [PROJECT_FILE]: opt({ run: 'x' }) } })), /run from .*a layer that may not carry it/)
})

test('T6: commandConfig() gives the command line the project\'s keys and folder, and refuses as the entries do (cli/DESIGN.md 2.2)', () => {
  const files = folder('/w/app')
  const project = notError(projectOf(undefined, sources({ files })))
  const home = { folder: '/w/app', project, main: 'server.ts' }
  assert.deepEqual(notError(commandConfig(sources({ files }))), { home, project })
  assert.deepEqual(notError(commandConfig(sources({ files, argv: ['get', 'orders', '--fero.hosts=a:1,b:2'], env: { FERO_RENDEZVOUS: '127.0.0.1:9', FERO_PROJECT: 'acme', FERO_RUN: 'b' } }))),
    { home, project: 'acme', run: 'b', hosts: ['a:1', 'b:2'], rendezvous: '127.0.0.1:9' })
  assert.deepEqual(notError(commandConfig(sources({ files: {} }))), { home: null })
  for (const pkg of ['{}', '{"main":3}', '{', '[]']) assert.equal(notError(commandConfig(sources({ files: { '/w/app/package.json': pkg } }))).home?.main, null, pkg)
  isConfig(commandConfig(sources({ files, argv: ['--fero.projct=x'] })), /the unknown option --fero\.projct/)
  isConfig(commandConfig(sources({ files, env: { FERO_RENDEZVOUS: 'here' } })), /rendezvous "here"/)
})

test('T6: a package.json that cannot be read is config naming it, at every entry, and the open rejects, never throws', async () => {
  const bad: Made = { cwd: '/w/app/src', files: { '/w/app/src/package.json': '<unreadable>', [PROJECT_FILE]: opt({ dir: '/p' }) } }
  const where = /the package\.json at \/w\/app\/src\/package\.json, where the project's fero\.opt\.ts is looked for, could not be read: EACCES/
  isConfig(settings(BASE, sources(bad)), where)
  isConfig(projectOf('shop', sources(bad)), where)
  isConfig(openConfig('orders', {}, false, sources(bad)), where)
  sourcesSeam(sources(bad))
  let opened: Promise<unknown> | undefined
  assert.doesNotThrow(() => { opened = fero('orders') }, 'the open gives a promise')
  await assert.rejects(opened as Promise<unknown>, (e: unknown) => e instanceof FeroError && e.code === 'config' && where.test(e.message))
  await assert.rejects(fero('orders', { ...BASE, server: true }), (e: unknown) => e instanceof FeroError && e.code === 'config' && where.test(e.message))
  // Whatever else the reader throws, the open rejects with it: here, variables that cannot be listed.
  const env = new Proxy({}, { ownKeys: () => { throw new Error('planted: no variables') } })
  sourcesSeam({ ...sources(), env })
  let thrown: Promise<unknown> | undefined
  assert.doesNotThrow(() => { thrown = fero('orders') }, 'the open gives a promise')
  await assert.rejects(thrown as Promise<unknown>, /planted: no variables/)
})

test('T6: the process\'s own reader reads a regular file alone: a folder or a loop of links is config naming it, and a FIFO is config, never a wait', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'config-files-'))
  try {
    const at = (cwd: string): Sources => ({ argv: [], env: {}, cwd, home: null, read: fileText, real: fs.realpathSync.native })
    // A good file is read, and a missing one is none.
    const good = path.join(tmp, 'good')
    fs.mkdirSync(good)
    fs.writeFileSync(path.join(good, 'package.json'), '{}')
    fs.writeFileSync(path.join(good, 'fero.opt.ts'), opt({ dir: '/p' }))
    assert.equal(notError(settings(without('dir'), at(good))).dir, '/p')
    assert.equal(fileText(path.join(good, 'none.ts')), null)
    assert.equal(fileText(path.join(good, 'package.json', 'x')), null, 'a file where a folder would be is none')
    // A package.json that is a folder, and one that is a loop of links.
    const folder = path.join(tmp, 'folder')
    fs.mkdirSync(path.join(folder, 'package.json'), { recursive: true })
    isConfig(settings(BASE, at(folder)), /the package\.json at .*folder\/package\.json, where the project's fero\.opt\.ts is looked for, could not be read: .*not a regular file/)
    const loop = path.join(tmp, 'loop')
    fs.mkdirSync(loop)
    fs.symlinkSync(path.join(loop, 'b'), path.join(loop, 'package.json'))
    fs.symlinkSync(path.join(loop, 'package.json'), path.join(loop, 'b'))
    isConfig(settings(BASE, at(loop)), /the package\.json at .*loop\/package\.json, .* could not be read: ELOOP/)
    // A fero.opt.ts that is a folder.
    fs.mkdirSync(path.join(folder, 'inner', 'fero.opt.ts'), { recursive: true })
    fs.writeFileSync(path.join(folder, 'inner', 'package.json'), '{}')
    isConfig(settings(BASE, at(path.join(folder, 'inner'))), /the project's fero\.opt\.ts \(.*inner\/fero\.opt\.ts\) could not be read: .*not a regular file/)
    // A FIFO named fero.opt.ts, read in a child process so that a read that waits fails the row
    // and never the suite.
    const fifo = path.join(tmp, 'fifo')
    fs.mkdirSync(fifo)
    fs.writeFileSync(path.join(fifo, 'package.json'), '{}')
    const made = spawnSync('mkfifo', [path.join(fifo, 'fero.opt.ts')])
    assert.equal(made.status, 0, 'mkfifo')
    const reader = new URL('../config.ts', import.meta.url).href
    const code = `const c = await import(${JSON.stringify(reader)}); const r = c.openConfig('-', ${JSON.stringify(BASE)}, false, { argv: [], env: {}, cwd: ${JSON.stringify(fifo)}, home: null, read: c.fileText }); console.log(JSON.stringify({ code: r.code, message: r.message }))`
    const r = spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', '--input-type=module', '-e', code], { encoding: 'utf8', timeout: 20_000 })
    assert.equal(r.signal, null, 'the read of a FIFO never ended')
    const got = JSON.parse(r.stdout) as { code: string, message: string }
    assert.equal(got.code, 'config', r.stderr)
    assert.match(got.message, /the project's fero\.opt\.ts \(.*fifo\/fero\.opt\.ts\) could not be read: .*not a regular file/)
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true })
  }
})

// ── T7, the process's keys (`config-cascade.3`) ─────────────────────────────────────────────

const RUNS = { project: 'shop', hosts: ['a:1', 'b:2'], me: 0, dir: '/d' }
/** What an open's call gives of the process's keys, settled by the layers, beside what the process runs with. */
const beside = (call: Record<string, unknown>, runs: Partial<Runs>, m: Made = {}): FeroError | null => {
  const given = notError(notError(openConfig('orders', call, false, sources(m))).given(PROCESS_KEYS))
  return unlike(given, { server: null, client: null, ...runs }, 'orders')
}

test('T7: a key in an open\'s call unlike one the process\'s server runs with is config, naming both values (config-cascade.3)', () => {
  const server = { ...RUNS, 'link.threads': 2 }
  isConfig(beside({ dir: '/e' }, { server }), /dir "\/e", while this process runs with dir "\/d"/)
  isConfig(beside({ me: 1 }, { server }), /me 1, while this process runs with me 0/)
  isConfig(beside({ hosts: ['a:1'] }, { server }), /hosts \["a:1"\], while this process runs with hosts \["a:1","b:2"\]/)
  isConfig(beside({ project: 'other' }, { server }), /project "other", while this process runs with project "shop"/)
  isConfig(beside({ link: { threads: 4 } }, { server }), /link\.threads 4, while this process runs with link\.threads 2/)
  isConfig(beside({ memory: '2GB' }, { server }), /memory 2\.0 GB, while this process runs with no memory/)
  isConfig(beside({ memory: '2GB' }, { client: { project: 'shop', memory: 2 ** 30 } }), /memory 2\.0 GB, while this process runs with memory 1\.0 GB/)
  assert.equal(beside({ memory: '1GB' }, { server: null, client: { project: 'shop', memory: 2 ** 30 } }), null)
  isConfig(beside({ spin: { us: 5 } }, { server }), /spin\.us 5, while this process runs with no spin\.us/)
  assert.equal(beside({ ...RUNS, link: { threads: 2 } }, { server }), null, 'the same again')
  assert.equal(beside({}, { server }), null, 'or none')
  assert.equal(beside({ ...RUNS, project: 'other' }, {}), null, 'nothing runs')
})

test('T7: a key in the call is compared as the layers settle it, so the same call twice is alike under a flag over both (config-cascade.3)', () => {
  const m = { argv: ['--fero.me=1', '--fero.dir=/f'] }
  assert.equal(beside(RUNS, { server: { ...RUNS, me: 1, dir: '/f' } }, m), null)
  isConfig(beside(RUNS, { server: RUNS }, m), /me 1, while this process runs with me 0/)
  // A run's name goes on the project, whoever names it.
  const run = { env: { FERO_RUN: 'b' } }
  assert.equal(beside({ project: 'shop' }, { server: { ...RUNS, project: 'shop@b' } }, run), null)
  isConfig(beside({ project: 'other' }, { client: { project: 'shop@b' } }, run), /project "other@b", while this process runs with project "shop@b"/)
})

test('T7: a client\'s project is the process\'s too, and a client has no other key of its own (config-cascade.3)', () => {
  isConfig(beside({ ...RUNS, project: 'other' }, { client: { project: 'shop' } }), /project "other", while this process runs with project "shop"/)
  assert.equal(beside(RUNS, { client: { project: 'shop' } }), null)
})

// ── T8, the opens ───────────────────────────────────────────────────────────────────────────

test('T8: under a world with the seam\'s sources, FERO_SERVER makes a bare open a server\'s, orders\' rung keeps it a client\'s, and a client\'s hosts reach its client as seeds', async () => {
  sourcesSeam(sources({ env: { FERO_SERVER: 'true', FERO_ORDERS_SERVER: 'false' } }))
  await aroundMain({}, async (line) => {
    void fero('totals')
    assert.deepEqual(line.calls, [{ call: 'open', name: 'totals', opts: Uint8Array.of(8, 0) }], 'call 8 for a bare open')
    line.calls.length = 0
    // orders' rung says false: the client's open, with no client in this process here.
    assert.match(String(await outcome(fero('orders'))), /no client runs in this process/)
    assert.deepEqual(line.calls, [])
  })
  // A client's hosts from a variable, or a flag, are the seeds its client is given.
  const seen: [string, unknown][] = []
  const client = { resource: (name: string, seeds: unknown) => { seen.push([name, seeds]); return { name } }, listen: () => {}, says: () => null }
  useClient(client as unknown as Client)
  try {
    sourcesSeam(sources({ env: { FERO_HOSTS: 'a:1', FERO_ORDERS_HOSTS: 'o:1, o:2' } }))
    await aroundMain({}, async (line) => {
      assert.equal(await outcome(fero('orders')), 'waiting', 'orders\' open waits on its client')
      assert.equal(await outcome(fero('totals')), 'waiting')
      assert.equal(await outcome(fero('items', { hosts: 'c:1' })), 'waiting')
      assert.deepEqual(line.calls, [])
    })
    sourcesSeam(sources({ argv: ['--fero.hosts=f:1'], env: { FERO_HOSTS: 'a:1' } }))
    await aroundMain({}, async () => {
      assert.equal(await outcome(fero('items', { hosts: 'c:1' })), 'waiting')
    })
    assert.deepEqual(seen, [['orders', ['o:1', 'o:2']], ['totals', ['a:1']], ['items', ['c:1']], ['items', ['f:1']]], 'each open\'s seeds: its rung, the global variable, its call, a flag over its call')
  } finally {
    useClient(null)
  }
  sourcesSeam(sources({ env: { FERO_SERVER: 'yes' } }))
  await aroundMain({}, async (line) => {
    isConfig(await outcome(fero('totals')), /server "yes" from FERO_SERVER/)
    assert.deepEqual(line.calls, [])
  })
  // The pin from a variable, and a server's key in the call: config naming both, no call made.
  sourcesSeam(sources({ env: { FERO_SERVER: 'false' } }))
  await aroundMain({}, async (line) => {
    isConfig(await outcome(fero('orders', { dir: '/d' })), /dir in the call makes a server, while server false from FERO_SERVER keeps it a client/)
    isConfig(await outcome(fero('orders', { listen: false })), /listen in the call makes a server, while server false from FERO_SERVER/)
    assert.deepEqual(line.calls, [])
  })
})

test('T8: a client\'s hosts from a variable or a flag pass over the call\'s rendezvous; the call\'s own hosts beside it are refused (SURFACE 5.7)', async () => {
  const seen: unknown[][] = []
  const client = { resource: (...a: unknown[]) => { seen.push(a); return { name: a[0] } }, listen: () => {}, says: () => null }
  useClient(client as unknown as Client)
  try {
    sourcesSeam(sources({ env: { FERO_HOSTS: 'a:1' } }))
    await aroundMain({}, async () => {
      assert.equal(await outcome(fero('items', { rendezvous: 'r:1' })), 'waiting', 'the open goes through the variable\'s hosts')
      isConfig(await outcome(fero('items', { hosts: 'c:1', rendezvous: 'r:1' })), /both hosts and rendezvous/)
    })
    sourcesSeam(sources({ argv: ['--fero.hosts=f:1'] }))
    await aroundMain({}, async () => {
      assert.equal(await outcome(fero('items', { hosts: 'c:1', rendezvous: 'r:1' })), 'waiting', 'the flag\'s hosts are over the call\'s')
    })
    assert.deepEqual(seen.map((a) => a.slice(0, 2)), [['items', ['a:1']], ['items', ['f:1']]], 'each open\'s seeds are the layer\'s hosts')
  } finally {
    useClient(null)
  }
})

test('T8: a client\'s reading keys from a variable or a flag reach its client, over the call\'s (spec/READS.md pick 15)', async () => {
  const seen: unknown[][] = []
  const client = { resource: (...a: unknown[]) => { seen.push(a); return { name: a[0] } }, listen: () => {}, says: () => null }
  useClient(client as unknown as Client)
  try {
    sourcesSeam(sources({ env: { FERO_LINGER_MS: '0' }, argv: ['--fero.orders.connect.wait=2s'] }))
    await aroundMain({}, async () => {
      assert.equal(await outcome(fero('orders', { hosts: 'c:1', linger: { ms: 9 }, connect: { wait: 300 } })), 'waiting')
      assert.equal(await outcome(fero('items', { hosts: 'c:1', linger: { ms: 9 }, connect: { wait: 300 } })), 'waiting')
      assert.equal(await outcome(fero('stock', { hosts: 'c:1' })), 'waiting')
      isConfig(await outcome(fero('totals', { hosts: 'c:1', linger: { ms: -1 } })), /linger\.ms -1/)
    })
    assert.deepEqual(seen.map((a) => [a[0], a[3]]), [['orders', { linger: 9, wait: 2000 }], ['items', { linger: 9, wait: 300 }], ['stock', { linger: 0, wait: 10_000 }]],
      'orders\' flag over the call, the call over the variable, the variable over the default')
  } finally {
    useClient(null)
  }
})

test('T8: under a world with no seam, the process\'s own variables and flags are not read', async () => {
  const had = process.env['FERO_SERVER']
  process.env['FERO_SERVER'] = 'true'
  process.env['FERO_DIRR'] = '/x'
  try {
    await aroundMain({}, async (line) => {
      assert.match(String(await outcome(fero('totals'))), /no client runs in this process/)
      assert.deepEqual(line.calls, [])
    })
  } finally {
    if (had === undefined) delete process.env['FERO_SERVER']
    else process.env['FERO_SERVER'] = had
    delete process.env['FERO_DIRR']
  }
})

test('T8: addonNamed() gives the loader FERO_ADDON: from the sources given, the seam\'s, else the process\'s; none when empty or unset (5.7 pick 11)', () => {
  assert.equal(addonNamed(sources({ env: { FERO_ADDON: '/x.so' } })), '/x.so')
  assert.equal(addonNamed(sources({ env: { FERO_ADDON: '' } })), undefined)
  assert.equal(addonNamed(sources()), undefined)
  // It is the loader's, not config: FERO_CONFIG=off leaves it read.
  assert.equal(addonNamed(sources({ env: { FERO_ADDON: '/x.so', FERO_CONFIG: 'off' } })), '/x.so')
  sourcesSeam(sources({ env: { FERO_ADDON: '/seam.so' } }))
  assert.equal(addonNamed(), '/seam.so')
  sourcesSeam(null)
  const had = process.env['FERO_ADDON']
  process.env['FERO_ADDON'] = '/process.so'
  try {
    assert.equal(addonNamed(), '/process.so')
  } finally {
    if (had === undefined) delete process.env['FERO_ADDON']
    else process.env['FERO_ADDON'] = had
  }
})

test('T8: moduleNamed() gives a test world FERO_SOLO, and neither file is taken for the other (spec/WORLD.md 5)', () => {
  const both = sources({ env: { FERO_ADDON: '/x.so', FERO_SOLO: '/w.wasm' } })
  assert.deepEqual([addonNamed(both), moduleNamed(both)], ['/x.so', '/w.wasm'])
  assert.equal(moduleNamed(sources({ env: { FERO_ADDON: '/x.so', FERO_SOLO: '' } })), undefined)
})

test('T8: developing() says whether the app is in development: unless NODE_ENV is production, from the sources given, the seam\'s, else the process\'s (spec/READS.md pick 14)', () => {
  for (const [v, want] of [['production', false], ['development', true], ['test', true], ['', true], ['Production', true]] as const) {
    assert.equal(developing(sources({ env: { NODE_ENV: v } })), want, v)
  }
  assert.equal(developing(sources()), true)
  // It is the app's, not config: FERO_CONFIG=off leaves it read.
  assert.equal(developing(sources({ env: { NODE_ENV: 'production', FERO_CONFIG: 'off' } })), false)
  sourcesSeam(sources({ env: { NODE_ENV: 'production' } }))
  assert.equal(developing(), false)
  sourcesSeam(null)
  assert.equal(developing(), process.env['NODE_ENV'] !== 'production')
})

// ── T9, the one reader (`config-cascade.1`) ─────────────────────────────────────────────────

/** Files of the product that may read config: the reader alone. */
const READER = 'server/config.ts'
/**
 * Readers in other lanes' files, owed to the reader (5.7 pick 11): each must still read here. None
 * since `server/line.ts` reads `FERO_ADDON` through `addonNamed()`.
 */
const OWED: Readonly<Record<string, RegExp>> = {}
/** Test and tool reads left (pick 12): skipped by the scan. */
const LEFT = (rel: string): boolean => rel === 'client/src/rule-env.ts' || /(^|\/)test\//.test(rel) || /(^|\/)bench\//.test(rel)

/**
 * The members of `process` the product reads today, none of them config: any other member, and
 * `process` taken whole, are reads the scan names.
 */
const MEMBERS = new Set(['on', 'prependListener', 'off', 'exit', 'platform', 'arch', 'dlopen', 'listenerCount', 'execPath', 'pid', 'kill', 'nextTick', 'memoryUsage'])

/** The reads in one file's text, comments masked, each where it starts and what it is. */
const readsIn = (text: string, strings: Uint8Array): [number, string][] => {
  const out: [number, string][] = []
  for (const m of text.matchAll(/\bprocess\b/g)) {
    // A word inside a string is text: the string itself is judged below.
    if (strings[m.index] === 1) continue
    const after = /^\s*\.\s*([A-Za-z_$][\w$]*)/.exec(text.slice(m.index + m[0].length))
    if (after === null) out.push([m.index, 'process taken whole'])
    else if (!MEMBERS.has(after[1] ?? '')) out.push([m.index, `process.${after[1]}`])
  }
  for (const m of text.matchAll(/(['"`])(?:node:)?process\1/g)) out.push([m.index, 'process named in a string'])
  for (const m of text.matchAll(/FERO_/g)) out.push([m.index, 'a FERO_ variable named'])
  for (const m of text.matchAll(/fero\.opt\b/g)) out.push([m.index, 'a fero.opt file named'])
  return out
}

/** The scan of `root`: each read outside the reader, and each owed reader gone. */
const scan = (root: string, owedList: Readonly<Record<string, RegExp>> = OWED): string[] => {
  const out: string[] = []
  const walk = (dir: string): string[] => fs.readdirSync(dir, { withFileTypes: true }).flatMap((d) => {
    if (d.name === 'node_modules') return []
    const p = path.join(dir, d.name)
    return d.isDirectory() ? walk(p) : /\.(ts|mts|js|mjs)$/.test(d.name) ? [p] : []
  })
  const files = [...walk(path.join(root, 'server')), ...walk(path.join(root, 'client', 'src'))]
  for (const f of files) {
    const rel = path.relative(root, f).split(path.sep).join('/')
    if (rel === READER || LEFT(rel)) continue
    const raw = fs.readFileSync(f, 'utf8')
    const strings = new Uint8Array(raw.length)
    // The whole text, comments masked: a read split across lines is still one read.
    let text: string = mask(raw, false, strings)
    const owed = owedList[rel]
    if (owed !== undefined) {
      const m = owed.exec(text)
      if (m === null) out.push(`${rel}: its owed read is gone: take it off the owed list (5.7 pick 11)`)
      else text = text.slice(0, m.index) + ' '.repeat(m[0].length) + text.slice(m.index + m[0].length)
    }
    for (const [at, what] of readsIn(text, strings)) out.push(`${rel}:${text.slice(0, at).split('\n').length}: ${what}`)
  }
  return out
}

test('T9: no file of server/ or client/src/ but the reader reads flags, variables or fero.opt files (config-cascade.1)', () => {
  assert.deepEqual(scan(repo), [])
})

test('T9: the scan catches each planted reader, and a stale owed one, in a scratch tree', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'config-scan-'))
  try {
    const copy = (rel: string): void => {
      fs.mkdirSync(path.dirname(path.join(tmp, rel)), { recursive: true })
      fs.copyFileSync(path.join(repo, rel), path.join(tmp, rel))
    }
    for (const rel of ['server/open.ts', 'server/line.ts', 'server/config.ts', 'client/src/client.ts', 'client/src/rule-env.ts']) copy(rel)
    assert.deepEqual(scan(tmp), [], 'the copy is clean')
    const plant = (rel: string, text: string, want: RegExp | null): void => {
      const f = path.join(tmp, rel)
      const was = fs.readFileSync(f, 'utf8')
      fs.writeFileSync(f, was + text)
      const got = scan(tmp)
      fs.writeFileSync(f, was)
      if (want === null) assert.deepEqual(got, [], `planted ${JSON.stringify(text)}`)
      else assert.ok(got.some((x) => want.test(x)), `planted ${JSON.stringify(text)} in ${rel}: ${JSON.stringify(got)}`)
    }
    plant('server/open.ts', '\nexport const planted = process.env.HOME\n', /server\/open\.ts:\d+: process\.env/)
    plant('client/src/client.ts', '\nexport const planted = process.argv[2]\n', /client\/src\/client\.ts:\d+: process\.argv/)
    plant('server/open.ts', '\nexport const planted = \'FERO_X\'\n', /a FERO_ variable named/)
    plant('server/open.ts', '\nexport const planted = \'./fero.opt.ts\'\n', /a fero\.opt file named/)
    plant('server/open.ts', '\nimport { env } from \'node:process\'\n', /process named in a string/)
    plant('server/open.ts', '\nexport const planted = process[\'env\']\n', /process taken whole/)
    plant('server/line.ts', '\nexport const planted = process.env.FERO_WASM\n', /server\/line\.ts:\d+:/)
    // Seven reads that a line-by-line scan lets through.
    plant('server/open.ts', '\nconst { env } = process\nexport const planted = env\n', /server\/open\.ts:\d+: process taken whole/)
    plant('server/open.ts', '\nexport const planted = process?.env\n', /process taken whole/)
    plant('server/open.ts', '\nexport const planted = process\n  .env\n', /server\/open\.ts:\d+: process\.env/)
    plant('server/open.ts', '\nexport const planted = (globalThis as any)[\'process\'].env\n', /process named in a string/)
    plant('server/open.ts', '\nexport const planted = Reflect.get(process, \'env\')\n', /process taken whole/)
    plant('client/src/client.ts', '\nconst pr = process; export const planted = pr.argv\n', /client\/src\/client\.ts:\d+: process taken whole/)
    plant('server/open.ts', '\nexport const planted = import(\'process\')\n', /process named in a string/)
    // The members the product reads are not config, nor is the word inside a message.
    plant('server/open.ts', '\nexport const planted = [process.platform, globalThis.process.execPath, \'no process runs\']\n', null)
    // A comment naming them all is no read.
    plant('server/open.ts', '\n// process.env, process.argv, node:process, FERO_X, fero.opt.ts\n/* process.execArgv */\n', null)
    // The reader and the test and tool reads left may read.
    plant('server/config.ts', '\nexport const planted = process.env.FERO_X\n', null)
    plant('client/src/rule-env.ts', '\nexport const planted = process.env.FERO_X\n', null)
    // The owed read gone: the list is stale. Nothing is owed now, so the list is a made-up one.
    const stale = { 'server/open.ts': /process\.env\[\s*'FERO_X'\s*\]/ }
    assert.ok(scan(tmp, stale).some((x) => /server\/open\.ts: its owed read is gone/.test(x)), 'a stale owed read')
    // And an owed read still there is passed over, as `server/line.ts`'s was.
    const open = path.join(tmp, 'server/open.ts')
    fs.appendFileSync(open, '\nexport const planted = process.env[\'FERO_X\']\n')
    assert.deepEqual(scan(tmp, stale), [], 'an owed read still there')
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true })
  }
})
