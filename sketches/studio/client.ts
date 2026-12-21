// SKETCH, throwaway: one client of the studio's demo app, Bramble. Nothing here is a promise or
// an API.
//
//   node sketches/studio/client.ts <web-checkout-1|web-checkout-2|staff-tablet|kitchen-screen> [<port base>]
//
// The checkouts place an order about every 380 ms with `place` and most of the time pay for it
// with `pay`. web-checkout-2 runs a newer build whose guest checkout sends the cart's items as
// `lines`, which `place` does not read (it throws). Now and then a cart asks for a slot before
// opening, which `place` refuses on purpose. The staff tablet adds notes, moves pickup slots
// (also on delivery orders, whose `pickup` is text, which fero refuses as bad-shape) and
// cancels a few orders. The kitchen screen shows `kitchen` live and marks a ticket ready now and
// then.
//
// It prints one line for each answer, for the studio's capture:
//   op {"c": client, "kind": "call"|"write", "key", "path", "m", "arg", "ms", "code", "answer", "reason"}
// `stop` on its input stops it, once every answer is in.
import readline from 'node:readline'
import { FeroError, fero } from '../../server/index.ts'

const NAME = process.argv[2] ?? 'web-checkout-1'
const base = Number(process.argv[3] ?? 47421)
const HOSTS = [0, 1, 2].map((i) => `127.0.0.1:${base + i}`)

let seed = [...NAME].reduce((a, c) => a * 31 + c.charCodeAt(0), 7) >>> 0
const rnd = (): number => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 32 }
const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)] as T

const CUSTOMERS = ['Maya Okafor', 'Tom Becker', 'Aisha Rahman', 'Leo Marchetti', 'Priya Nair', 'Sam Whitfield', 'Ines Duarte', 'Kenji Watanabe', 'Grace Mensah', 'Olu Adeyemi', 'Hannah Kowalski', 'Ravi Patel', 'Chloe Martin', 'Diego Alvarez', 'Fatima Zahra', 'Ben Carter', 'Mei Lin', 'Nora Lindqvist', 'Yusuf Demir', 'Ella Fitzgerald', 'Arjun Mehta', 'Lucy Hart', 'Omar Haddad', 'Zoe Brennan', 'Felix Wagner']
const SKUS = ['sourdough', 'croissant', 'cinnamon-bun', 'oat-flat-white', 'baguette', 'rye-loaf']
const SLOTS = ['07:30', '08:00', '08:30', '09:00', '09:30', '10:00', '10:30', '11:00']
const NOTES = ['no bag please', 'birthday, a candle please', 'call on arrival', 'gluten-free box if possible', 'will be 5 minutes late']
const REASONS = ['customer called to cancel', 'out of rye today', 'duplicate order']

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => { link?.close(); process.exit(0) })
const keep = setInterval(() => {}, 1000)
link = await fero.connect('bramble')
const orders = await fero('orders', { hosts: HOSTS })
const kitchen = await fero('kitchen', { hosts: HOSTS })
clearInterval(keep)
type Methods = { place(c: unknown): PromiseLike<unknown>, pay(p: unknown): PromiseLike<unknown>, cancel(w: unknown): PromiseLike<unknown> }
const at = orders.data as unknown as Record<string, Methods>
console.log('opened')

let open = 0
let stopping = false
const report = (o: Record<string, unknown>, t: number, p: PromiseLike<unknown>, then?: (v: unknown) => void): void => {
  open++
  p.then(
    (v) => { open--; console.log(`op ${JSON.stringify({ c: NAME, ...o, ms: Math.round(performance.now() - t), code: 'done', answer: v ?? null })}`); then?.(v) },
    (e: unknown) => {
      open--
      const f = e instanceof FeroError ? e : null
      console.log(`op ${JSON.stringify({ c: NAME, ...o, ms: Math.round(performance.now() - t), code: f?.code ?? 'error', reason: f?.reason ?? null, detail: f?.detail ?? String(e) })}`)
    },
  )
}
const call = (key: string, m: keyof Methods, arg: unknown, then?: (v: unknown) => void): void => {
  const t = performance.now()
  report({ kind: 'call', key, m, arg }, t, (at[key] as Methods)[m](arg), then)
}
const write = (key: string, path: string[], value: unknown, to = orders): void => {
  const t = performance.now()
  report({ kind: 'write', ...(to === orders ? {} : { resource: 'kitchen' }), key, path, value }, t, to.set([key, ...path], value))
}
interface Live { connect(fn: (value: Record<string, unknown>) => void): unknown }

let timer: ReturnType<typeof setInterval>
if (NAME.startsWith('web-checkout')) {
  const me = Number(NAME.at(-1))
  let k = 0
  timer = setInterval(() => {
    const key = `ord-${1000 + 2 * ++k + me}`
    const n = 1 + Math.floor(rnd() * 3)
    const big = rnd() < 0.02
    const items = Array.from(new Set(Array.from({ length: n }, () => pick(SKUS)))).map((sku) => ({ sku, qty: big ? 24 : 1 + Math.floor(rnd() * 3) }))
    const guest = me === 2 && rnd() < 0.09
    const customer = guest ? 'Guest' : pick(CUSTOMERS)
    const pickup = rnd() < 0.2 ? 'delivery' : { slot: rnd() < 0.03 ? '07:00' : pick(SLOTS), name: customer.split(' ')[0] }
    const cart = guest ? { customer, lines: items, pickup } : { customer, items, pickup }
    call(key, 'place', cart, (v) => {
      if (rnd() < 0.88) setTimeout(() => call(key, 'pay', { card: `•• ${4000 + Math.floor(rnd() * 5999)}`, amount: (v as { total: number }).total }), 120 + Math.floor(rnd() * 400))
    })
  }, 380)
} else if (NAME === 'kitchen-screen') {
  let tickets: Record<string, { status?: string }> = {}
  ;(kitchen.data as unknown as Live).connect((v) => { tickets = v as typeof tickets })
  timer = setInterval(() => {
    const todo = Object.keys(tickets).filter((k) => tickets[k]?.status === 'to make')
    if (todo.length > 3) write(todo[0] as string, ['status'], 'ready', kitchen)
  }, 1500)
} else {
  const seen: string[] = []
  ;(orders.data as unknown as Live).connect((v) => { seen.length = 0; seen.push(...Object.keys(v)) })
  timer = setInterval(() => {
    if (seen.length < 5) return
    const key = pick(seen.slice(-30))
    const r = rnd()
    if (r < 0.4) write(key, ['note'], pick(NOTES))
    else if (r < 0.88) write(key, ['pickup', 'slot'], pick(SLOTS.slice(3)))
    else call(key, 'cancel', { reason: pick(REASONS) })
  }, 900)
}

readline.createInterface({ input: process.stdin }).on('line', (l) => {
  if (l.trim() !== 'stop' || stopping) return
  stopping = true
  clearInterval(timer)
  const wait = setInterval(() => {
    if (open > 0) return
    clearInterval(wait)
    console.log('settled')
  }, 50)
})
