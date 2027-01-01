// What the app's code prints as a call of it runs again (debug/DESIGN.md 2.4). To know what a call
// does takes more runs than one, and one of them is heard.
let heard = true

/** From here on what this process prints goes to `say`, and nowhere else. */
export const hear = (say: (text: string) => void): void => {
  const write = (x: string | Uint8Array, ...more: unknown[]): boolean => {
    if (heard) say(typeof x === 'string' ? x : Buffer.from(x).toString())
    const done = more.find((f) => typeof f === 'function')
    if (done !== undefined) process.nextTick(done)
    return true
  }
  // No screen is there to colour for.
  for (const out of [process.stdout, process.stderr]) Object.assign(out, { isTTY: false, write })
}

/** `run`, with nothing it prints heard. */
export const silently = async <T>(run: () => Promise<T>): Promise<T> => {
  const was = heard
  heard = false
  try { return await run() } finally { heard = was }
}
