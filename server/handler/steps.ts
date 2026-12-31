// The steps of a life (spec/STEPS.md 1): each partition's in a line, in the order their calls were
// taken (`method-steps.7`), and what they ask, handed down together.
//
// A step's handler is called when it is first in its line, or as soon as the one before it has ended
// and only waits to be judged: its first question then goes behind that end, and is judged only if
// that one stood. The handlers of a turn run together, each in its own partition; once the microtasks
// they made have run, what they ask goes down as one line call a group, and is answered in the call. So
// a round is a microtask turn: it goes on until no step asks more, at most ROUNDS of them before other
// work has its turn.
//
// When a round comes, a step that has begun and neither asks nor has ended waits for something
// outside. It is given until the next step of the main thread, and then ended (`method-steps.9`).
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { rule } from '../../client/src/rule.ts'
import type { Line } from '../line.ts'
import type { Step } from './step.ts'

/** The rounds between two steps of the main thread. */
const ROUNDS = 64

/** What is said to a call's questions, at first: grown to what a call's may take. */
const ROOM = 64 << 10

/** A partition's steps not over, in order, and how many of them have been started. */
interface Row { readonly steps: Step[], begun: number }

/** One line call: a group's questions, whose they are, and the room for what is said. */
interface Asked { readonly number: number, readonly group: number, readonly w: Writer, readonly steps: Step[], room: number }

export class Steps {
  readonly #line: () => Line
  readonly #poke: () => void
  readonly #rows = new Map<string, Row>()
  /** The steps found waiting for something outside. */
  #idle = new Set<Step>()
  #said = new Uint8Array(ROOM)
  #rounds = 0
  /** Whether a round is on its way; whether one waits for the main thread's next step. */
  #soon = false
  #held = false
  #starting = false
  /** The line calls made and the questions in them, for the tests' counts. */
  readonly counts = { calls: 0, questions: 0 }

  /** `poke` asks for a step of the main thread. */
  constructor(line: () => Line, poke: () => void) {
    this.#line = line
    this.#poke = poke
  }

  #key(s: Step): string { return `${s.at.number}:${JSON.stringify(s.on)}` }

  /** A call taken: the last of its line. */
  add(s: Step): void {
    const key = this.#key(s)
    const row = this.#rows.get(key) ?? { steps: [], begun: 0 }
    row.steps.push(s)
    this.#rows.set(key, row)
    this.moved(s)
  }

  /** `s` may have a question more, or have ended. */
  readonly moved = (s: Step): void => {
    this.#idle.delete(s)
    const row = this.#rows.get(this.#key(s))
    if (row !== undefined) this.#begin(row)
    if (this.#soon) return
    this.#soon = true
    // After every microtask there is: each handler has then gone as far as it can.
    queueMicrotask(() => { process.nextTick(() => { this.#round() }) })
  }

  /** Calls the handlers whose turn it is. Off, each at once (`method-steps.7`). */
  #begin(row: Row): void {
    // A handler that ends in its call is seen by the loop below, not by one inside it.
    if (this.#starting) return
    this.#starting = true
    for (;;) {
      const next = row.steps[row.begun], before = row.steps[row.begun - 1]
      if (next === undefined || !(before === undefined || rule('method-steps.7', () => before.ends, true))) break
      row.begun++
      next.start()
    }
    this.#starting = false
  }

  /** One round: each line's questions as far as they go, one call a group, and what was said. */
  #round(): void {
    this.#soon = false
    if (this.#rounds++ >= ROUNDS) {
      this.#held = true
      this.#poke()
      return
    }
    const asked = new Map<string, Asked>()
    for (const { steps } of this.#rows.values()) {
      let behind = false
      for (const s of steps) {
        if (!s.asks) {
          if (s.started) this.#idle.add(s)
          break
        }
        const { number, group } = s.at
        const key = `${number}:${group}`
        const a = asked.get(key) ?? { number, group, w: new Writer(256), steps: [], room: 0 }
        asked.set(key, a)
        a.steps.push(s)
        const { ends } = s
        a.room += s.put(a.w, behind)
        if (!ends) break
        behind = true
      }
    }
    for (const a of asked.values()) this.#ask(a)
    if (asked.size > 0) this.#next()
    if (this.#idle.size > 0) this.#poke()
  }

  #ask({ number, group, w, steps, room }: Asked): void {
    if (this.#said.length < room) this.#said = new Uint8Array(Math.max(room, 2 * this.#said.length))
    this.counts.calls++
    this.counts.questions += steps.length
    const n = this.#line().step(number, group, w.bytes(), this.#said)
    const r = new Reader(this.#said.subarray(0, n))
    for (const s of steps) s.said(r)
    if (!r.done()) throw new Error('fero: bytes after what call 10 said')
  }

  /** The steps that are over leave their lines, each line's next begins, and another round comes. */
  #next(): void {
    for (const [key, row] of this.#rows) {
      const over = row.steps.findIndex((s) => !s.over)
      const n = over < 0 ? row.steps.length : over
      row.steps.splice(0, n)
      row.begun = Math.max(0, row.begun - n)
      const [first] = row.steps
      if (first === undefined) this.#rows.delete(key)
      else this.moved(first)
    }
  }

  /** The main thread's step begins: what waits for something outside is ended, and a round held back comes. Gives whether any handler may run. */
  tick(): boolean {
    this.#rounds = 0
    const idle = this.#idle
    this.#idle = new Set()
    for (const s of idle) {
      // An await alone tells no one: it may have a question by now.
      if (!s.asks) s.waited()
      this.moved(s)
    }
    const held = this.#held
    this.#held = false
    for (const { steps } of held ? this.#rows.values() : []) if (steps[0] !== undefined) this.moved(steps[0])
    return held || idle.size > 0
  }

  /** Whether it waits for the main thread's next step. */
  get waits(): boolean { return this.#held || this.#idle.size > 0 }

  /** The steps `gone` names are let go: their group's copy leads no more, or their resource closed. */
  lose(gone: (s: Step) => boolean): void {
    for (const { steps } of this.#rows.values()) for (const s of steps) if (gone(s)) { s.lose(); this.#idle.delete(s) }
    this.#next()
  }
}
