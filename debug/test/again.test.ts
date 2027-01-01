// A saved call run again with an app's own file (debug/DESIGN.md 2.4, 5 bars 2, 3 and 5): the same
// with the code it ran with, the first thing that differs with a changed one, and nothing outside.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import dgram from 'node:dgram'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import net, { type AddressInfo } from 'node:net'
import { once } from 'node:events'
import os from 'node:os'
import path from 'node:path'
import { again } from '../again.ts'

const dir = mkdtempSync(path.join(os.tmpdir(), 'fero-again-'))
after(() => { rmSync(dir, { recursive: true }) })
const write = (name: string, text: string): string => {
  const file = path.join(dir, name)
  writeFileSync(file, text)
  return file
}

const CALL = write('pay-o12.case', `{
  "fero": "a saved call", "form": 1, "table": "orders", "on": ["o12"], "method": "pay", "arg": {"amount":2},
  "turns": [
    {"did":[{"question":{"first":true,"end":{"code":0,"value":"paid"},"writes":[{"rows":["o12"],"value":{"paid":2}}]}}]},
    {"told":[{"said":{"said":"stands","results":[{"$undefined":true}],"rows":[]}}]}
  ]
}
`)

let n = 0
/** An app's file whose \`pay\` runs \`body\` and then does what the recorded one did. */
const app = (body: string, paid = 'arg.amount'): string => write(`app-${++n}.ts`, `
import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
import net from 'node:net'
import fs from 'node:fs'
import dgram from 'node:dgram'
import { lookup } from 'node:dns/promises'
import { spawn } from 'node:child_process'
net.createServer().listen(80)
const stock = await fero('stock', { server: true })
void stock.set('tea', { left: 5 })
await fero('orders', { server: true, methods: { pay: { at: 'row', async run(arg: { amount: number }, ctx: any) {
  ${body}
  ctx.at.set({ paid: ${paid} })
  return 'paid'
} } } })
throw new Error('the file goes no further than the open of the call\\'s table')
void [net, fs, dgram, lookup, spawn]
`)

test('a call does the same with the code it ran with', async () => {
  assert.deepEqual(await again(CALL, app('')), { differs: null, reached: [], repeats: true })
  // What it waits for in its own process is no difference.
  assert.equal((await again(CALL, app('await new Promise((ok) => setTimeout(ok, 30))'))).differs, null)
})

test('a change shows as what the call did then and does now', async () => {
  const { differs, repeats } = await again(CALL, app('', 'arg.amount + 1'))
  const write = (x: typeof differs extends infer D ? D : never, which: 'then' | 'now'): unknown => {
    const did = x?.[which]
    return did?.kind === 'question' ? did.question.writes[0]?.change.value : null
  }
  assert.deepEqual([differs?.what, write(differs, 'then'), write(differs, 'now'), repeats], ['question 1: its write 1', { paid: 2 }, { paid: 3 }, true])
  // One that draws its own number does another thing each time.
  assert.equal((await again(CALL, app('', 'Math.random()'))).repeats, false)
})

test('a call run again reaches nothing outside', async () => {
  const heard: string[] = []
  const server = net.createServer(() => { heard.push('a connection') }).listen(0, '127.0.0.1')
  const packets = dgram.createSocket('udp4').on('message', () => { heard.push('a packet') }).bind(0, '127.0.0.1')
  await Promise.all([once(server, 'listening'), once(packets, 'listening')])
  const { port } = server.address() as AddressInfo, udp = packets.address().port, file = path.join(dir, 'written')
  try {
    for (const [body, to] of [
      [`await fetch('http://127.0.0.1:${port}/card')`, `connects to 127.0.0.1:${port}`],
      [`await new Promise((ok, no) => { net.connect(${port}, '127.0.0.1', ok).on('error', no) })`, `connects to 127.0.0.1:${port}`],
      [`dgram.createSocket('udp4').send('x', ${udp}, '127.0.0.1')`, `sends a packet to 127.0.0.1:${udp}`],
      ['await lookup(\'shop.example.com\')', 'looks up shop.example.com'],
      ['spawn(\'touch\', [\'x\'])', 'starts touch'],
      [`fs.writeFileSync(${JSON.stringify(file)}, 'x')`, `writes ${file}`],
    ] as const) {
      const ran = await again(CALL, app(body))
      assert.deepEqual(ran.reached, [to])
      assert.equal(ran.differs?.what, 'question 1: its end', body)
      // A handler that goes on without it is held to what it then does.
      assert.deepEqual(await again(CALL, app(`try { ${body} } catch {}`)), { differs: null, reached: to.startsWith('writes') ? [] : [to], repeats: true })
    }
  } finally {
    server.close()
    packets.close()
  }
  assert.deepEqual(heard, [])
  assert.ok(!existsSync(file))
})

test('a file that gives the call no code says why', async () => {
  const fero = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}\n`
  for (const [text, why] of [
    [`${fero}await fero('stock', { server: true })`, /opens no server of orders; it opened stock$/],
    ['throw new Error(\'no key\')', /threw before it opened orders: no key$/],
    [`${fero}await fero('orders', { server: true, rows: 'grouped' })`, /opens orders with other rows than the call had/],
    [`${fero}await fero('orders', { server: true, methods: 5 })`, /methods that is not an object/],
    ['process.exit(3)', /ended its process, with 3, before the call had run$/],
  ] as const) await assert.rejects(again(CALL, write(`none-${++n}.ts`, text)), why)
  // One that lacks the method is refused as its server would.
  assert.equal((await again(CALL, write('bare.ts', `${fero}await fero('orders', { server: true })`))).differs?.what, 'question 1: its end')
  await assert.rejects(again(write('not.case', '{}'), app('')), /not a saved call/)
})
