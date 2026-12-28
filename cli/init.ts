// `fero init` (cli/DESIGN.md 1.2): a small project in this folder. It never writes over a file.
import fs from 'node:fs'
import path from 'node:path'
import { Asked, type Command } from './ask.ts'
import { note, say } from './out.ts'

const SERVER = `// Serves the resource \`orders\`. Start it with: npx fero run
import { fero } from 'fero'

await fero.server()
await fero('orders', { server: true })
console.log('orders is open')
`

const CLIENT = `// Writes an order, and reads it back. Start it beside a running server with: node client.ts
import { fero } from 'fero'

const link = await fero.connect()
const orders: any = await fero('orders')

await orders.data['o-1'].set({ item: 'tea', qty: 2 })
console.log(await orders.data['o-1'].get())

link.close()
`

/** The version this command is, for the project's package.json. */
const version = (): string => {
  const own = new URL('../package.json', import.meta.url)
  return fs.existsSync(own) ? (JSON.parse(fs.readFileSync(own, 'utf8')) as { version: string }).version : '*'
}

/** A folder's name as a package's: lowercase letters, digits and dashes. */
const nameOf = (folder: string): string =>
  path.basename(folder).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'app'

export const init: Command = {
  name: 'init',
  words: '',
  about: 'start a project in this folder',
  run: () => {
    const here = process.cwd()
    const pkg = { name: nameOf(here), private: true, type: 'module', main: 'server.ts', dependencies: { fero: version() } }
    const files: readonly (readonly [string, string])[] = [
      ['package.json', `${JSON.stringify(pkg, null, 2)}\n`], ['server.ts', SERVER], ['client.ts', CLIENT], ['.gitignore', 'node_modules/\n'],
    ]
    const there = files.filter(([f]) => fs.existsSync(path.join(here, f))).map(([f]) => f)
    if (there.includes('server.ts')) throw new Asked('this folder has a server.ts already', 'Run it with fero run, or start a project in an empty folder.')
    for (const [f, text] of files) {
      if (there.includes(f)) continue
      fs.writeFileSync(path.join(here, f), text, { flag: 'wx' })
      say(`wrote  ${f}`)
    }
    if (there.includes('package.json')) note('kept   package.json: give it "type": "module", "main": "server.ts" and the dependency fero')
    say('next   npm install, then npx fero run')
    return Promise.resolve(0)
  },
}
