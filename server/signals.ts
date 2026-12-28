// Ctrl-C, and SIGTERM (spec/SHELL.md 2.12; `open.7`): one listener a signal for all that this
// process runs, its server and each child `fero.spawn` started. It is in place while any of them
// is, so a process with none keeps Node's default.
import { rule } from '../client/src/rule.ts'

const SIGNALS = ['SIGINT', 'SIGTERM'] as const
const stops = new Set<() => unknown>()

const onSignal = (sig: NodeJS.Signals): void => {
  // Every other listener is the app's, which then ends the process itself.
  const alone = process.listenerCount(sig) === 1
  void Promise.allSettled([...stops].map((f) => f())).then(() => { if (rule('open.7', () => alone, false)) process.exit(0) })
}

/**
 * Has a signal run `stop` and wait for it, then end the process with 0, until the function given
 * back is called. A server gives nothing to run: it stops cleanly at the process's `exit`.
 */
export const onStop = (stop: () => unknown = () => {}): (() => void) => {
  const mine = (): unknown => stop()
  // First of all listeners: one of the app's given by `once` is off before it runs, and still counts.
  if (stops.size === 0) for (const s of SIGNALS) process.prependListener(s, onSignal)
  stops.add(mine)
  return () => {
    if (stops.delete(mine) && stops.size === 0) for (const s of SIGNALS) process.off(s, onSignal)
  }
}
