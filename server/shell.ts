// The live main thread (spec/SHELL.md 2.8, "As built at H8", pick 12): a server's JavaScript
// stepped by its own addon, outside any world, for H9's `fero.spawn` to build on.
//
// startShell(settings) starts the line (server/line.ts loads the addon and starts the server),
// makes the life's Main with the founding the settings give (each host a voter) and its take
// room the line's, opens `#sessions`, and steps it as a world's runner does: at each wake,
// begin(), turn(), then finish() after one macrotask, so app code's reactions to the turn run
// first; every 10 ms, a step with no turn once due() has passed (a lease's renew, a deriver's
// pause, an own ask waiting out its line wait); and, soon, a step with no turn when the life's
// client asks for a drain outside a step, since a live server's app code runs at any time (an
// own write made after an await). One step at a time: a wake or an ask that comes during a
// step is taken by the next. A throw from a step is the product's fault, and stops the
// process, as a kernel fault does (pick 6). stopShell() stops the timer, the server and the line.
import { type Settings, lineRoom, startLine, stopLine } from './line.ts'
import { Main, useMain } from './main.ts'
import { lifeData } from './backing.ts'
import { Client } from '../client/src/client.ts'
import { every, mono, soon } from '../client/src/world.ts'

/** How often the shell asks whether a step with no turn is due, in ms. */
export const DUE_MS = 10

/** How long an own ask refused `retry` or `no-leader` waits before it goes again, in ms (pick 13). */
export const LINE_WAIT_MS = 50

/** The live shell, while it runs. */
let shell: { main: Main, stop: () => void } | null = null

/** Starts this process's server and its main thread. Gives the life's Main. */
export const startShell = (settings: Settings): Main => {
  if (shell !== null) throw new Error('fero: this process\'s shell is already started')
  let busy = false, woke = false, wanted = false, asked = false, stopped = false
  let main: Main | null = null
  const step = (): void => {
    if (busy || stopped || main === null) return
    busy = true
    wanted = false
    const m = main
    const turn = woke
    woke = false
    m.begin()
    if (turn) m.turn()
    soon(() => {
      if (stopped) return
      m.finish()
      busy = false
      if (woke || wanted) step()
    })
  }
  /** A step with no turn, soon: the client asked for a drain outside a step. */
  const want = (): void => {
    wanted = true
    if (asked) return
    asked = true
    soon(() => { asked = false; if (wanted) step() })
  }
  startLine(settings, () => { woke = true; step() })
  try {
    main = new Main({
      founding: { voters: settings.hosts.length, hosts: settings.hosts },
      client: (o) => new Client({ ...o, project: settings.project, lineWait: LINE_WAIT_MS }),
      data: lifeData(),
      room: lineRoom(),
      poke: want,
    })
    useMain(main)
    main.system('#sessions')
  } catch (e) {
    stopped = true
    useMain(null)
    stopLine()
    throw e
  }
  const m = main
  const timer = every(DUE_MS, () => {
    const due = m.due()
    if (due !== null && due <= mono()) step()
  })
  shell = {
    main: m,
    stop: () => {
      stopped = true
      timer()
      useMain(null)
      stopLine()
    },
  }
  // The start's own step: the open's hand-in, as a world's runner steps a life's start.
  step()
  return m
}

/** Stops the shell: its timer, its server and its line. */
export const stopShell = (): void => {
  if (shell === null) throw new Error('fero: no shell runs')
  const s = shell
  shell = null
  s.stop()
}
