// Runs every example's check, four at a time: node all.ts [<text in the name> ...]
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

const here = import.meta.dirname
const only = process.argv.slice(2)
const names = fs.readdirSync(here).sort().filter((n) => fs.existsSync(path.join(here, n, 'check.ts')) && (only.length === 0 || only.some((o) => n.includes(o))))

const red: string[] = []
// The slow ones are last in the series, so they start first.
const waiting = [...names].reverse()
const one = async (): Promise<void> => {
  for (let name = waiting.shift(); name !== undefined; name = waiting.shift()) {
    const started = performance.now()
    let out = ''
    const child = spawn(process.execPath, [path.join(here, name, 'check.ts')], { stdio: ['ignore', 'pipe', 'pipe'] })
    for (const s of [child.stdout, child.stderr]) s.setEncoding('utf8').on('data', (text: string) => { out += text })
    const code = await new Promise((ended) => { child.on('close', ended) })
    const ok = code === 0 && out.endsWith('\nok\n')
    if (!ok) red.push(name)
    console.log(`${ok ? 'ok  ' : 'FAIL'}  ${name}  ${((performance.now() - started) / 1000).toFixed(1)} s${ok ? '' : `\n${out}`}`)
  }
}
await Promise.all([one(), one(), one(), one()])
console.log(red.length === 0 && names.length > 0 ? `ok examples: ${names.length}` : `FAILED examples: ${red.join(', ') || 'none found'}`)
process.exitCode = red.length === 0 && names.length > 0 ? 0 : 1
