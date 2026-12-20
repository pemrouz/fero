// The real half's app (a sketch): the first example's `orders`, with one method instead of plain
// writes, in an old and a new version. The servers run `oldMethods`; the replay runs both.
//
// `place(amount)` on `orders.<order>`: the old version takes any amount, writes it to the row and
// answers the order and its amount. The new version, as an agent might write it to "check the
// amount", refuses an amount past 7: a refusal the caller sees, and no write.
import type { Handler } from '../../../server/run.ts'

interface Row { set(v: unknown): PromiseLike<unknown> & { then: PromiseLike<unknown>['then'] } }

const place = (check: boolean): Handler => (amount, ctx) => {
  const n = amount as number
  if (check && n > 7) throw new Error(`amount ${n} is past 7`)
  const h = (ctx.at as Row).set(n)
  h.then(() => {}, () => {})
  return { order: String(ctx.at).split('.')[1], amount: n }
}

export const oldMethods: Readonly<Record<string, Handler>> = { place: place(false) }
export const newMethods: Readonly<Record<string, Handler>> = { place: place(true) }
