// Ctrl-C, and SIGTERM (spec/SHELL.md 2.12; `open.7`): one listener a signal for all that this
// process runs, its server, its client and each child `fero.spawn` started. It is in place while
// any of them is, so a process with none keeps Node's default.
import { rule } from '../client/src/rule.ts'

const SIGNALS = ['SIGINT', 'SIGTERM'] as const
/** What a signal runs, each with whether the process then ends with 0. */
const stops = new Map<() => unknown, boolean>()

const onSignal = (sig: NodeJS.Signals): void => {
  // Every other listener is the app's, which then ends the process itself.
  const alone = process.listenerCount(sig) === 1
  const clean = [...stops.values()].includes(true)
  void Promise.allSettled([...stops.keys()].map((f) => f())).then(() => {
    if (!rule('open.7', () => alone, false)) return
    // A client alone ends as Node.js has it, by the signal, so a shell's loop stops too.
    if (!clean) process.on('exit', () => { process.off(sig, onSignal); process.kill(process.pid, sig) })
    process.exit(0)
  })
}

/**
 * Has a signal run `stop` and wait for it, then end the process with 0, until the function given
 * back is called; or, not `clean`, as the signal would have.
 */
export const onStop = (stop: () => unknown, clean = true): (() => void) => {
  // First of all listeners: one of the app's given by `once` is off before it runs, and still counts.
  if (stops.size === 0) for (const s of SIGNALS) process.prependListener(s, onSignal)
  stops.set(stop, clean)
  return () => {
    if (stops.delete(stop) && stops.size === 0) for (const s of SIGNALS) process.off(s, onSignal)
  }
}

/**
 * Has the process's `exit` run `end`, a signal's too, until the function given back is called: a
 * server's or a client's end when no code of the app's asked for one. Nothing it starts is waited for.
 */
export const onExit = (end: () => void, clean = true): (() => void) => {
  process.on('exit', end)
  const off = onStop(() => {}, clean)
  return () => { process.off('exit', end); off() }
}
