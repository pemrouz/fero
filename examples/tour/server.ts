// The server of the API tour: the resources its code opens, by the names it gives them.
import { fero, op } from '../../server/index.ts'

export interface Item { stock: number, price: number }
export interface Msg { text: string, stars: number }
export interface Order { user: string, cents: number, paid: boolean }

// Section 1, server.ts: methods make a server. Its first rows are set like any others.
const shop = await fero.of<Item>()('shop', {
  methods: {
    sell: { at: 'row', run: (n: number, ctx) => ctx.at.stock.set(op.incr(-n, { min: 0 })) },
    ping: () => 'pong',
  },
})
export type Shop = typeof shop
await shop.set(['widgets'], { stock: 10, price: 5 })

const parts = await fero<Item>('parts', { server: true })
const chat = await fero<Msg>('chat', { server: true, rows: 'grouped' })
export type Parts = typeof parts
export type Chat = typeof chat

// 2.9, derive.ts: the record form, and the one with rows.
const orders = await fero<Order>('orders', { server: true })
const counts = await fero<number>('counts', { server: true })
const paid = await fero<number>('paid', { server: true })
export type Orders = typeof orders
export type Sums = typeof counts
fero.derive(orders, counts, (e) => {
  if (e.value) return counts.set([e.value.user], op.incr(1), { from: e })
})
fero.derive(orders, paid, (e, { row, prev }) => {
  if (row?.paid && !prev?.paid) return paid.set([row.user], op.incr(row.cents), { from: e })
}, { rows: true })
