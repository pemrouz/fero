// The config a command reads (cli/DESIGN.md 2.2), the run it names, and how a project's name is shown.
import { type CommandConfig, RUN_NAME, commandConfig } from '../server/config.ts'
import { FeroError } from '../client/src/error.ts'
import { Asked } from './ask.ts'

/** The config a command reads; a refusal of it is thrown. */
export const settings = (): CommandConfig => {
  const c = commandConfig()
  if (c instanceof FeroError) throw c
  return c
}

/** The project's folder, or what to do when there is none. */
export const homeOf = (c: CommandConfig): NonNullable<CommandConfig['home']> => {
  if (c.home === null) throw new Asked('there is no package.json here or above', 'Go to your project\'s folder first, or start one with fero init.')
  return c.home
}

/** The run a command names, by `--as` or as the config has it; undefined for none. */
export const runNamed = (c: CommandConfig, as: string | undefined): string | undefined => {
  if (as !== undefined && !RUN_NAME.test(as)) throw new Asked(`--as ${as} is no name for a run`, 'Use letters, digits, dots and dashes.')
  return as ?? c.run
}

/** A project's name for a person: without the characters that tell its folder from others. */
export const short = (project: string): string => project.replace(/-[0-9a-f]{8}(?=@|$)/, '')
