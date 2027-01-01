// The methods and the check an app's own file gives a resource (debug/DESIGN.md 2.4): the file is
// loaded as it is, and its opens are taken here before any server starts.
import { fileURLToPath, pathToFileURL } from 'node:url'
import { FeroError } from '../client/src/error.ts'
import { depthOf } from '../client/src/shape.ts'
import type { Rows } from '../client/src/shape.ts'
import { checkOf } from '../server/check.ts'
import { methodsOf } from '../server/handler/methods.ts'
import { type Stage, setStage } from '../server/shared.ts'
import type { Code } from './play.ts'

/** What an open that is not the one looked for gives: a handle that the file may go on with, whose every call never ends. */
const idle = (): unknown => new Proxy(() => {}, {
  get: (_of, name) => (name === 'then' || typeof name === 'symbol' ? undefined : idle()),
  apply: () => Object.assign(new Promise(() => {}), { [Symbol.asyncIterator]: () => ({ next: () => new Promise(() => {}) }) }),
})

/** Where the app's own code is that an error is of, by its stack; '' where it has no place there. */
const placeOf = (e: unknown): string => {
  const at = e instanceof Error ? /^(?:.*[( ])?((?:file:|\/|[A-Za-z]:\\)[^()]*:\d+(?::\d+)?)\)?$/m.exec(e.stack ?? '')?.[1] : undefined
  return at === undefined || at.startsWith(import.meta.url) ? '' : `, at ${at.startsWith('file:') ? fileURLToPath(at) : at}`
}

/** How long the app's file may take to open the resource, in ms. */
const LONG = 30_000

/** What the app's file gives a resource. */
export interface App extends Code {
  /** The same as its open says it. */
  readonly open: Readonly<Record<'methods' | 'check', unknown>>
}

/** What `file`'s server open of `table` says, or an error that says why there is none. The file goes no further than that open. */
export const appIn = (file: string, table: string, rows: Rows): Promise<App> => new Promise((ok, no) => {
  const opened = new Set<string>()
  const none = (why: string): void => { no(new Error(`${file} ${why}${opened.size === 0 ? '' : `; it opened ${[...opened].join(', ')}`}`)) }
  const first: Stage['first'] = (name, o, server) => {
    if (server) opened.add(name)
    if (!server || name !== table) return Promise.resolve(idle() as never)
    const methods = methodsOf(name, o['methods']), check = checkOf(name, o['check'])
    if (methods instanceof FeroError) no(methods)
    else if (check instanceof FeroError) no(check)
    else if (depthOf((o['rows'] ?? true) as Rows) !== depthOf(rows)) none(`opens ${table} with other rows than the call had`)
    else ok({ methods, check, open: { methods: o['methods'], check: o['check'] } })
    return new Promise(() => {})
  }
  setTimeout(() => { none(`did not open ${table} within ${LONG / 1000} s`) }, LONG).unref()
  // An open is given to `first` before it reads anything else of its stage.
  setStage({ names: new Set<string>(), first } as unknown as Stage)
  import(pathToFileURL(file).href).then(() => { none(`opens no server of ${table}`) }, (e: unknown) => {
    // An open of another copy of fero comes to that one, which may start no server here.
    const other = e instanceof Error && e.name === 'FeroError' && !(e instanceof FeroError)
    none(other ? `opens ${table} with another copy of fero than this one, ${fileURLToPath(new URL('..', import.meta.url))}` : `threw before it opened ${table}: ${e instanceof Error ? e.message : String(e)}${placeOf(e)}`)
  })
})
