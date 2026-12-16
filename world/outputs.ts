// The `outputs` monitor of `text-key` (server/DESIGN.md 2.8, as built at S6, picks 18 to 20; 5.2's
// row): what a server life's app reads through `data` over a server's rows. At each life's open of
// each resource the app builds the views pick 18 names over the handle's `data`, and a `connect`
// mirror; the runner captures them inside the server's step, at the open and after each turn whose
// takes held a kind 7 or kind 8 item of the resource. Each capture reds:
//
//   (a) a long-lived output that differs from the same view built fresh over a new `filter` of
//       `data` (a view made twice on one parent is shared, so the fresh ones need a parent of
//       their own), read once and disposed: a take told wrong or not at all (`data-backing.3`);
//   (b) a capture whose rows, text keys and values, are another capture's, of any server, and
//       whose outputs are not byte-equal (ROWSTORE 7; BACKING 5 item 6 gives every output one
//       order, so unordered ones too).
//
// And at the seed's end, (c): each server's last capture of each resource must hold the rows of
// the plain fold of the resource's committed log: a key given out by row number is red
// (`data-backing.5`). The runner reds (d), a call 3 on a `text-key` seed, itself.
//
// This file loads `data`, so the runner loads it only with the TypeScript clients, as it loads
// the endpoints.
import { value } from 'data'
import type { Data } from '../server/backing.ts'
import type { Fold } from './log.ts'

/**
 * A value that is not a number counts as 0 (pick 18), and so does one that is not a safe whole
 * number: `base`'s scripted frames write a NaN, and a sum kept as rows change stays NaN once it
 * met one, where a sum made fresh does not; a float's sum would move with the order it was made in.
 */
const num = (v: unknown): number => (Number.isSafeInteger(v) ? (v as number) : 0)

/** The views' names, in the order a capture reads them; the mirror is read last. */
const VIEWS = ['source', 'az', 'za', 'limit', 'reverse', 'keys', 'group', 'distinct', 'length', 'sum'] as const
type Views = Record<(typeof VIEWS)[number], { readonly [value]: unknown }>

/** Pick 18's views over `src`, and every node made, in the order made. */
const build = (src: Data): { views: Views, made: { dispose(): void }[] } => {
  const m = src.map((v, k) => ({ m: num(v) % 5, k }))
  const n = src.map(num)
  const views = {
    source: src,
    az: m.az('m'),
    za: m.za('m', 4),
    limit: src.limit(3),
    reverse: src.reverse(),
    keys: src.keys(),
    group: src.group((v) => num(v) % 3),
    distinct: src.distinct((v) => num(v) % 4),
    length: src.length(),
    sum: n.sum(),
  }
  return { views, made: [m, n, views.az, views.za, views.limit, views.reverse, views.keys, views.group, views.distinct, views.length, views.sum] }
}

/** Each view's output as JSON, in `data`'s order. */
const read = (views: Views): string[] => VIEWS.map((k) => JSON.stringify(views[k][value]) ?? 'undefined')

/** Rows as one text: each key and value, the keys in code unit order. */
const rowsText = (rows: Iterable<readonly [string, unknown]>): string => JSON.stringify([...rows].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))

/** A long text cut for a red line. */
const cut = (s: string): string => (s.length > 300 ? `${s.slice(0, 300)}...` : s)

/** One life's views over one resource, and its mirror. */
interface Life {
  readonly life: number
  readonly data: Data
  readonly views: Views
  readonly anchor: { v?: unknown }
}

/** The counts of the reach line (pick 20): captures, and those whose rows another server's capture held. */
export interface OutputCounts { captures: number, compared: number }

export class Outputs {
  /** Each server's views of its life, by `<server> <resource>`. */
  readonly #lives = new Map<string, Life>()
  /** Resources opened in the step under way, by `<server> <resource>`: captured at its end. */
  readonly #opened = new Set<string>()
  /** Each rows text seen this seed, by resource: the outputs captured over it and the servers that captured it. */
  readonly #seen = new Map<string, { outputs: string, servers: Set<number> }>()
  /** Each server's last capture of each resource: its life and its rows. */
  readonly #last = new Map<string, { life: number, rows: string }>()
  readonly counts: OutputCounts = { captures: 0, compared: 0 }

  /** A new seed: nothing kept from the last. */
  begin(): void {
    this.#lives.clear()
    this.#opened.clear()
    this.#seen.clear()
    this.#last.clear()
  }

  /** A life's open of `name` resolved: its views and its mirror, over `data`, captured at the step's end. */
  open(at: number, life: number, name: string, data: Data): void {
    const { views } = build(data)
    const anchor: { v?: unknown } = {}
    data.connect(anchor, 'v')
    this.#lives.set(`${at} ${name}`, { life, data, views, anchor })
    this.#opened.add(`${at} ${name}`)
  }

  /**
   * The end of server `at`'s step in life `life`: a capture of each resource it opened in the
   * step and of each in `told`, the resources whose kind 7 or kind 8 items its takes held. Gives
   * the first red, or null.
   */
  step(at: number, life: number, told: ReadonlySet<string>): string | null {
    const names = new Set<string>()
    for (const k of this.#opened) if (k.startsWith(`${at} `)) names.add(k.slice(k.indexOf(' ') + 1))
    for (const name of told) names.add(name)
    for (const k of [...this.#opened]) if (k.startsWith(`${at} `)) this.#opened.delete(k)
    for (const name of [...names].sort()) {
      const l = this.#lives.get(`${at} ${name}`)
      if (l === undefined || l.life !== life) continue
      const red = this.#capture(at, name, l)
      if (red !== null) return red
    }
    return null
  }

  #capture(at: number, name: string, l: Life): string | null {
    this.counts.captures++
    const where = `monitor: outputs: server ${at} life ${l.life}: ${name}`
    const long = [...read(l.views), JSON.stringify(l.anchor.v) ?? 'undefined']
    // (a): the same views made fresh, over a parent of their own, read once and disposed.
    const parent = l.data.filter(() => true)
    const fresh = build(parent)
    const now = read(fresh.views)
    const rows = rowsText(Object.entries(fresh.views.source[value] as Record<string, unknown>))
    for (const n of fresh.made.reverse()) n.dispose()
    parent.dispose()
    now.push(now[0] as string)
    for (let k = 0; k < long.length; k++) {
      if (long[k] !== now[k]) return `${where}'s ${VIEWS[k] ?? 'mirror'} is ${cut(long[k] as string)}, and built fresh ${cut(now[k] as string)}`
    }
    // (b): the same rows give the same bytes, on any server.
    const outputs = long.join('\n')
    const key = `${name}\n${rows}`
    const seen = this.#seen.get(key)
    if (seen === undefined) this.#seen.set(key, { outputs, servers: new Set([at]) })
    else {
      if (seen.outputs !== outputs) return `${where}: the rows ${cut(rows)} give outputs ${cut(outputs)}, where another capture of them gave ${cut(seen.outputs)}`
      if (!seen.servers.has(at)) {
        this.counts.compared++
        seen.servers.add(at)
      }
    }
    this.#last.set(`${at} ${name}`, { life: l.life, rows })
    return null
  }

  /**
   * (c), at the seed's end: each server's last capture of each resource, in its life now
   * (`lives`), holds the rows of the plain fold of the resource's log. Gives the first red, or
   * null.
   */
  end(folds: ReadonlyMap<string, Fold>, lives: readonly number[]): string | null {
    for (const [name, fold] of folds) {
      const want = rowsText([...fold.rows].flatMap(([row, vs]) => {
        const v = vs.at(-1)?.value
        return v === undefined ? [] : [[row, v] as const]
      }))
      for (let at = 0; at < lives.length; at++) {
        const last = this.#last.get(`${at} ${name}`)
        if (last === undefined || last.life !== lives[at]) return `monitor: outputs: server ${at} life ${lives[at]}: no capture of ${name}`
        if (last.rows !== want) return `monitor: outputs: server ${at} life ${last.life}: its last capture of ${name} holds the rows ${cut(last.rows)}, and the fold of its log ${cut(want)}`
      }
    }
    return null
  }
}
