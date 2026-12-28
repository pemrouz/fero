// This server's copy of the target, as the deriver's tests share it (the deriver's page, 2.4):
// what call 6's marks form and call 9's fresh point give a life.
import { type Local, type MarkAt } from '../marks.ts'

export class Copy {
  /** The target's marks, as the copy has applied them. */
  marks: MarkAt[] = []
  /** What was asked, in order: `marks` or `point`. */
  readonly log: string[] = []
  /** What the next reads of the marks throw, in order; none once none is left. */
  faults: unknown[] = []
  /** What each fresh point gives, in order, reached or not; a function runs at the point first, as a copy that catches up, and may throw, as a point the main thread refuses, or wait. Reached once none is left. */
  points: (boolean | (() => boolean | Promise<boolean>))[] = []

  readonly local: Local = {
    marks: (h) => {
      this.log.push('marks')
      if (this.faults.length > 0) throw this.faults.shift()
      return this.marks.filter((m) => (m.stream >> 12n) === ((1n << 51n) | h))
    },
    point: () => {
      this.log.push('point')
      const p = this.points.shift() ?? true
      return Promise.resolve(typeof p === 'function' ? p() : p)
    },
  }

  /** How many times `what` was asked. */
  asked(what: 'marks' | 'point'): number { return this.log.filter((x) => x === what).length }
}
