// Which file has the code a call is run again with (cli/DESIGN.md 2.7), and what a person can do
// about one that gives none.
import fs from 'node:fs'
import path from 'node:path'
import { KEEPS, inRun, jsonOf, mainIn } from '../server/config.ts'
import { Asked, Failed } from './ask.ts'
import { runs } from './door.ts'
import { settings, short } from './place.ts'

const NAME = 'Name the file your server starts from, as in run 3 --with server.ts.'

/** What a file's text is, null where there is none. */
const textIn = (file: string): string | null => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null)

/** The file that the run in `folder` was started with, or, once it has ended, its project's main one. */
const startOf = async (folder: string): Promise<string | null> => {
  const dir = path.resolve(folder), run = path.basename(dir), home = path.resolve(dir, '../..'), its = jsonOf(textIn(path.join(home, KEEPS)))
  const up = (await runs()).find((r) => r.run === run && (r.home === null ? r.project === inRun(String(its['project']), run) : r.home === its['folder']))
  if (up?.home === null) throw new Failed(`${short(up.project)} is up and does not say which file it was started with`, NAME)
  const main = mainIn(textIn(path.join(home, 'package.json')))
  return up?.file ?? (main === null ? null : path.join(home, main))
}

/** This folder's project's main file, which a saved call is run with. */
const mainHere = (): string | null => {
  const { home } = settings()
  return home === null || home.main === null ? null : path.join(home.folder, home.main)
}

/** The file with the code a call is run again with: the one named, else the one that the run in `folder` was started with, null for a saved call, which has no run. */
export const codeOf = async (folder: string | null, named: string | undefined): Promise<string> => {
  const file = named ?? (folder === null ? mainHere() : await startOf(folder))
  if (file === null) throw new Asked('which code is it to run with?', NAME)
  if (!fs.existsSync(file)) throw new Asked(`there is no file ${file}`, NAME)
  return path.relative('', file)
}

/** What `asked` of the library comes to, which runs the app's `file`; `hint` is what to do where it is not the file that is wrong. */
export const withCode = async <A>(file: string, asked: Promise<A>, hint = 'Mend it, or name another file with --with.'): Promise<A> => {
  try { return await asked } catch (e) {
    // What the file did in a process of its own is an error with no name; any other is a fault here.
    if (!(e instanceof Error) || e instanceof Asked || e.name !== 'Error') throw e
    const why = e.message.replaceAll(path.resolve(file), file)
    throw new Failed(why, why.includes(' opens no server of ') ? NAME : why.includes(' another copy of fero ') ? 'Use the one your project has: npx fero debug.' : why.startsWith(file) ? 'Mend it, or name another file with --with.' : hint)
  }
}
