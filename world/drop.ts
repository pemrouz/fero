// The world `drop` (spec/DROP.md 7, its frame): a table that every client and server life opens, writes
// and reads while any of them removes it, and opens again once it went. `Stock` is a seed's record of
// it and its monitors; `StockClient` and `StockServer` are what a client and a server life do there.
import { type Opened, open } from '../client/src/index.ts'
import type { Client } from '../client/src/client.ts'
import { drop } from '../client/src/drop.ts'
import { FeroError } from '../client/src/error.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { type ServerOpened, drop as dropHere, fero } from '../server/open.ts'
import type { Main } from '../server/main.ts'
import type { App, Draw } from './app.ts'
import { hex } from './items.ts'
import { insideFault } from './monitor.ts'
import { STOCK } from './wasm.ts'

/** The one method of it, which writes its row, on the seeds whose writes are calls. */
export const PUT = 'put'
const KEYS = ['k0', 'k1', 'k2', 'k3'] as const
/** The most writes a client has out on it, and the most ticks from a table's end to the next open of it. */
const OUT_MOST = 4, AWAY_MOST = 60

/** A row: the id of the table it was written to, and a number no other write of the seed has. */
interface Row { readonly of: string, readonly n: number }
type Rows = Readonly<Record<string, Row>>

/** A write, or a call that writes, on a handle of the table `of`. */
interface Ask { readonly who: string, readonly key: string, readonly of: string, readonly n: number, readonly at: number, attempt: boolean, answer: { readonly version: string | null } | { readonly code: string } | null }
/** A removal asked at `at`, when it was told done, and whether it has no answer yet. */
interface Gone { readonly who: string, readonly at: number, done: number | null, out: boolean }

/** When an open started: in the count of all things, and how many crashes a next life had followed by then. */
interface Since { readonly at: number, readonly over: number }

/** One seed's record of the table, each thing with its place in one count of them all. */
export class Stock {
  /** Whether its writes are calls of a method. */
  readonly calls: boolean
  readonly asks: Ask[] = []
  readonly gone: Gone[] = []
  /** Each table of the name by its id: when a handle of it was first had. */
  readonly tables = new Map<string, number>()
  #count = 0
  /** The crashes so far, and how many servers are down. */
  #crashes = 0
  #down = 0
  /** The crashes while a removal had no answer, and the removals told done while a server was down. */
  #crashedIn = 0
  #missed = 0
  /** When each server was last seen without the table open. */
  readonly #without: number[] = []

  constructor(calls: boolean) { this.calls = calls }

  next(): number { return ++this.#count }

  get now(): Since { return { at: this.#count, over: this.#crashes - this.#down } }

  /** A handle of the table `id` was had. */
  had(id: string): void { if (!this.tables.has(id)) this.tables.set(id, this.next()) }

  /** What `who` writes through a handle of the table `of`. */
  ask(who: string, key: string, of: string): Ask {
    const at = this.next()
    const a: Ask = { who, key, of, n: at, at, attempt: true, answer: null }
    this.asks.push(a)
    return a
  }

  /** `who` asks for the table to be removed. */
  drops(who: string): Gone {
    const g: Gone = { who, at: this.next(), done: null, out: true }
    this.gone.push(g)
    return g
  }

  dropped(g: Gone): void {
    g.done = this.next()
    g.out = false
    if (this.#down > 0) this.#missed++
  }

  /**
   * `open-refused`: an open of the name that started at `since` was told that no server has it. So
   * each had none at some moment since: between two tables of the name, or as its life ended.
   */
  refused(who: string, since: Since): string | null {
    const had = this.#without.filter((at) => at < since.at).length, crashed = this.#crashes - since.over
    return had <= crashed ? null : `monitor: open-refused: ${who}'s open of ${STOCK} was told that no server has it, and ${had} had it open all the while, with ${crashed} crashes`
  }

  /** After each step of the world: `crashes` ended a server's life so far, `down` servers have no life, and `open` says which have the table open, or had as they crashed. */
  stepped(crashes: number, down: number, open: readonly boolean[]): void {
    open.forEach((has, k) => { if (!has) this.#without[k] = this.#count })
    if (crashes > this.#crashes && this.gone.some((g) => g.out)) this.#crashedIn++
    this.#crashes = crashes
    this.#down = down
  }

  /** How many attempts `who` made: a write refused at its call, its handle closed, is none. */
  made(who: string): number { return this.asks.filter((a) => a.who === who && a.attempt).length }

  /** `no-old-row`: a handle of the table `of` gave only rows written through one of it. */
  shows(who: string, of: string, rows: Iterable<readonly [string, unknown]>): string | null {
    for (const [key, row] of rows) {
      const r = row as Row
      if (r.of !== of) return `monitor: no-old-row: ${who}: row ${key} of ${STOCK} ${of.slice(0, 8)} is ${JSON.stringify(r)}, written to another table`
    }
    return null
  }

  /**
   * `no-done-after`, at the seed's end: once a removal is told done, no write started later on a
   * handle of a table had before that removal was asked is told done.
   */
  check(): string | null {
    for (const g of this.gone) {
      if (g.done === null) continue
      for (const a of this.asks) {
        if (a.at > g.done && a.answer !== null && 'version' in a.answer && (this.tables.get(a.of) as number) < g.at) {
          return `monitor: no-done-after: ${a.who} wrote ${a.key} to ${STOCK} ${a.of.slice(0, 8)} after ${g.who}'s drop of it was told done, and was told done`
        }
      }
    }
    return null
  }

  /**
   * `drop-keeps`: a write to the table `of` that was told done, and that `rows`, which one client's
   * link shows by their versions, holds neither at that write nor at a later one; or null.
   */
  missing(who: string, of: string, rows: ReadonlyMap<string, string>): string | null {
    for (const a of this.asks) {
      if (a.of !== of || a.answer === null || !('version' in a.answer) || a.answer.version === null) continue
      const shown = rows.get(a.key)
      if (shown === undefined || readVersionText(shown).seq < readVersionText(a.answer.version).seq) {
        return `monitor: drop-keeps: ${a.who}'s write of ${a.key} to ${STOCK} ${a.of.slice(0, 8)} was told done at ${a.answer.version}, and ${who} shows it at ${shown ?? 'no row'}`
      }
    }
    return null
  }

  /** What the seed did, for the counts. */
  tally(into: Record<StockCount, number>): void {
    into['drops told done'] += this.gone.filter((g) => g.done !== null).length
    into['tables'] += this.tables.size
    if (this.tables.size > 2) into['seeds of three tables']++
    into['crashes during a drop'] += this.#crashedIn
    into['drops done with a server down'] += this.#missed
    for (const a of this.asks) {
      if (a.answer === null) continue
      const key = 'version' in a.answer ? 'writes told done' : a.answer.code === 'closed unknown' ? 'writes unknown at a drop' : a.answer.code === 'closed refused' ? 'writes refused at a drop' : 'writes ended otherwise'
      into[key]++
    }
  }
}

export const STOCK_COUNTS = {
  'drops told done': 0, tables: 0, 'seeds of three tables': 0, 'crashes during a drop': 0, 'drops done with a server down': 0,
  'writes told done': 0, 'writes unknown at a drop': 0, 'writes refused at a drop': 0, 'writes ended otherwise': 0,
}
export type StockCount = keyof typeof STOCK_COUNTS
/** What it must meet in 200 seeds. */
export const STOCK_MUST: readonly StockCount[] = ['drops told done', 'seeds of three tables', 'crashes during a drop', 'drops done with a server down', 'writes told done', 'writes unknown at a drop', 'writes refused at a drop']

/** The one table's handle that either side has now. */
interface Lens { set(v: Row): PromiseLike<{ version?: string }>, [step: string]: any }

/** What both sides share: a write of a row through a handle, recorded, and an end that a good write may come to. */
const write = (stock: Stock, who: string, of: string, key: string, at: Lens, client: Client, over: () => void, red: (text: string) => void): void => {
  const { session } = client
  const a = stock.ask(who, key, of), row: Row = { of, n: a.n }
  const sent = stock.calls ? at[PUT](row) as PromiseLike<{ version?: string }> : at.set(row)
  sent.then((ack) => {
    a.answer = { version: ack?.version ?? null }
    over()
  }, (e: unknown) => {
    const fe = e instanceof FeroError ? e : null
    a.answer = { code: fe === null ? String(e) : `${fe.code} ${fe.outcome}` }
    a.attempt = fe?.attempt !== undefined
    over()
    // A call whose answer was lost is not run again, and a session that lapsed takes its writes with it.
    const may = fe?.code === 'closed' || (fe?.code === 'unknown' && fe.outcome === 'unknown' && stock.calls) || (fe?.code === 'lapsed' && client.session !== session)
    if (!may) red(`world: ${who}: a write to ${STOCK} ended ${a.answer.code}: ${fe?.hint ?? ''}`)
  })
}

/** A client's handle: its table's id, its rows by their versions as its link shows them, whether that had its first call, and whether the table went. */
interface On { readonly f: Opened, readonly of: string, readonly rows: Map<string, string>, first: boolean, over: boolean }

/** A client's part, drawn at its ticks. */
export class StockClient {
  readonly who: string
  readonly #app: App
  readonly #client: Client
  readonly #process: number
  readonly #draw: Draw
  readonly #stock: Stock
  readonly #hosts: readonly string[]
  #on: On | null = null
  #opening = false
  #now = 0
  #opensAt = 0
  #out = 0
  #dropping = false
  /** Whether the last table took a write of its in the heal. */
  #healed: string | null = null

  constructor(app: App, client: Client, process: number, draw: Draw, stock: Stock, hosts: readonly string[]) {
    this.who = `client ${process}`
    this.#app = app
    this.#client = client
    this.#process = process
    this.#draw = draw
    this.#stock = stock
    this.#hosts = hosts
  }

  #red(text: string): void { this.#app.fault ??= text }

  started(): boolean { return this.#opening || this.#out > 0 || this.#dropping || this.#on !== null }

  /** What the heal still waits for, or null: its drop, its open, a write of its to the last table, and each write to that told done in its link. */
  unsettled(): string | null {
    if (this.#dropping) return `a drop of ${STOCK} not ended`
    if (this.#on === null || this.#on.over || !this.#on.first) return `${STOCK} not open`
    if (this.#out > 0) return `${this.#out} writes to ${STOCK} not answered`
    return this.#healed === this.#on.of ? this.#stock.missing(this.who, this.#on.of, this.#on.rows) : `no write to the last ${STOCK}`
  }

  tick(tick: number, healing: boolean): void {
    const d = this.#draw
    this.#now = tick
    if (this.#on?.over === true) {
      this.#on = null
      this.#opensAt = tick + (healing ? 0 : d.below(AWAY_MOST))
    }
    if (this.#on === null) {
      if (!this.#opening && (healing || tick >= this.#opensAt)) this.#open()
      return
    }
    const on = this.#on
    if (healing) {
      if (this.#healed !== on.of && this.#out === 0 && on.first) this.#write(on)
      return
    }
    if (d.chance(200) && this.#out < OUT_MOST) this.#write(on)
    if (d.chance(50)) this.#read(on)
    if (!this.#dropping && d.chance(8)) this.#drop()
  }

  #open(): void {
    this.#opening = true
    const since = this.#stock.now
    open(STOCK, { hosts: [...this.#hosts] }).then((f) => {
      this.#opening = false
      const of = hex(this.#client.resource(STOCK, []).id)
      this.#stock.had(of)
      const on: On = { f, of, rows: new Map<string, string>(), first: false, over: false }
      this.#on = on
      const link = (f.data as Lens)['connect']((value: Rows, c: { diff: readonly { key: string, row: Row | undefined, version: string | undefined }[] }) => {
        on.first = true
        for (const e of c.diff) {
          if (e.row === undefined) on.rows.delete(e.key)
          else on.rows.set(e.key, e.version as string)
        }
        const red = this.#stock.shows(this.who, of, Object.entries(value))
        if (red !== null) this.#red(red)
      })
      link.closed.then(() => { this.#red(`world: ${this.who}: its link on ${STOCK} ended with no error`) }, (e: unknown) => {
        on.over = true
        if (!(e instanceof FeroError) || e.code !== 'closed' || e.hint?.includes('fero.drop()') !== true) this.#red(`world: ${this.who}: its link on ${STOCK} ended ${String(e)}`)
      })
    }, (e: unknown) => {
      this.#opening = false
      const red = e instanceof FeroError && e.code === 'wrong-cluster' ? this.#stock.refused(this.who, since) : `world: ${this.who}: its open of ${STOCK} failed: ${String(e)}`
      if (red === null) this.#opensAt = this.#now + 1 + this.#draw.below(AWAY_MOST)
      else this.#red(red)
    })
  }

  #write(on: On): void {
    const key = KEYS[this.#draw.below(KEYS.length)] as string
    this.#out++
    write(this.#stock, this.who, on.of, key, (on.f.data as Lens)[key], this.#client, () => {
      this.#out--
      if (!on.over) this.#healed = on.of
    }, (text) => { this.#red(text) })
  }

  #read(on: On): void {
    const key = KEYS[this.#draw.below(KEYS.length)] as string
    ;((on.f.data as Lens)[key].get({ fresh: true }) as PromiseLike<Row | undefined>).then((row) => {
      const red = row === undefined ? null : this.#stock.shows(this.who, on.of, [[key, row]])
      if (red !== null) this.#red(red)
    }, (e: unknown) => {
      const fe = e instanceof FeroError ? e : null
      const red = insideFault(this.#process, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, `a read of ${STOCK}`)
      if (red !== null) this.#red(red)
    })
  }

  #drop(): void {
    const g = this.#stock.drops(this.who)
    this.#dropping = true
    drop(STOCK, { hosts: [...this.#hosts] }, () => this.#client).then(() => {
      this.#dropping = false
      this.#stock.dropped(g)
    }, (e: unknown) => {
      this.#dropping = false
      g.out = false
      if (!(e instanceof FeroError) || e.code !== 'timeout') this.#red(`world: ${this.who}: its drop of ${STOCK} ended ${String(e)}`)
    })
  }
}

/** A server life's part: it has the table open, writes to it, and on some lives drops it. */
export class StockServer {
  readonly who: string
  readonly #main: Main
  readonly #draw: Draw
  readonly #stock: Stock
  readonly #red: (text: string) => void
  #on: ServerOpened | null = null
  /** The table's id, by the number of its open. */
  readonly #idOf: () => string
  #opening = false
  #out = 0
  #dropping = false
  #opensAt: number
  #dropsAt: number | null
  #gone: Gone | null = null

  constructor(who: string, main: Main, draw: Draw, stock: Stock, now: number, idOf: () => string, red: (text: string) => void) {
    this.who = who
    this.#main = main
    this.#draw = draw
    this.#stock = stock
    this.#idOf = idOf
    this.#red = red
    this.#opensAt = now
    this.#dropsAt = draw.chance(333) ? now + 50 + draw.below(250) : null
  }

  /** Whether it has the table open. */
  get open(): boolean { return this.#on !== null }

  /** What the heal still waits for, or null. */
  unsettled(): string | null {
    return this.#dropping ? `${this.who}'s drop of ${STOCK} not ended` : this.#on === null || this.#out > 0 ? `${STOCK} not open at ${this.who}, or a write of it not answered` : null
  }

  /** A crash ended the life: its removal hears nothing more. */
  lost(): void { if (this.#gone !== null) this.#gone.out = false }

  /** At the end of each step of the server: a table that went is opened again after a while. */
  look(now: number, healing: boolean): void {
    if (this.#on !== null && this.#went(this.#on)) {
      this.#on = null
      this.#opensAt = now + (healing ? 0 : this.#draw.below(AWAY_MOST))
      // A step at that time.
      const off = this.#main.ticker({ tick: (t) => t >= this.#opensAt && (off(), this.#open(), true), due: () => this.#opensAt })
    }
    if (this.#dropsAt !== null && now >= this.#dropsAt) {
      this.#dropsAt = null
      if (!healing) this.#drop()
    }
  }

  #went(h: ServerOpened): boolean {
    try {
      return h.data === undefined
    } catch (e) {
      if (!(e instanceof FeroError) || e.hint?.includes('fero.drop()') !== true) this.#red(`world: ${this.who}: its handle of ${STOCK} ended ${String(e)}`)
      return true
    }
  }

  start(): void { this.#open() }

  #open(): void {
    if (this.#opening) return
    this.#opening = true
    const put = { [PUT]: { at: 'row', run: async (v: Row, { at }: { at: { set(v: Row): PromiseLike<unknown> } }) => await at.set(v) } }
    fero(STOCK, { server: true, ...(this.#stock.calls ? { methods: put } : {}) } as never).then((x) => {
      const h = x as ServerOpened
      this.#opening = false
      this.#on = h
      const of = this.#idOf()
      this.#stock.had(of)
      if (this.#stock.calls) return
      for (const key of ['s0', 's1']) {
        this.#out++
        const at = { set: (row: Row) => h.set([key], row) } as unknown as Lens
        write(this.#stock, this.who, of, key, at, this.#main.client() as Client, () => { this.#out-- }, this.#red)
      }
    }, (e: unknown) => {
      this.#opening = false
      this.#red(`world: ${this.who}: its open of ${STOCK} failed: ${String(e)}`)
    })
  }

  #drop(): void {
    const g = this.#stock.drops(this.who)
    this.#gone = g
    this.#dropping = true
    dropHere(STOCK).then(() => {
      this.#dropping = false
      this.#stock.dropped(g)
    }, (e: unknown) => {
      this.#dropping = false
      g.out = false
      if (!(e instanceof FeroError) || e.code !== 'timeout') this.#red(`world: ${this.who}: its drop of ${STOCK} ended ${String(e)}`)
    })
  }
}
