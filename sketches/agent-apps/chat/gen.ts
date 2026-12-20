// Makes the traffic: one actions file per client, from a seed, so a run can be done again.
//
//   node gen.ts <dir> [<seed>] [<posts per client>]
import fs from 'node:fs'
import path from 'node:path'

export const CLIENTS = ['c1', 'c2', 'c3']
export const ROOMS: Record<string, string> = { lobby: 'Lobby', dev: 'Dev', ops: 'Ops' }

export const gen = (dir: string, seed = 7, posts = 60): void => {
  let s = seed >>> 0
  const rnd = (): number => { s = (s * 1664525 + 1013904223) >>> 0; return s / 2 ** 32 }
  const pick = <T>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)] as T
  fs.mkdirSync(dir, { recursive: true })
  for (const c of CLIENTS) {
    const acts: unknown[] = []
    for (const [room, name] of Object.entries(ROOMS)) acts.push({ op: 'make', room, name })
    // Each client joins two or three rooms; c1 joins all, so every room has talk.
    const mine = Object.keys(ROOMS).filter((r, i) => c === 'c1' || rnd() < 0.7 || i === CLIENTS.indexOf(c))
    for (const room of mine) acts.push({ op: 'join', room })
    let k = 0
    while (k < posts) {
      const r = rnd()
      const room = pick(mine)
      if (r < 0.7) acts.push({ op: 'post', room, id: `${c}-${++k}`, text: `${c} says ${k} in ${room}` })
      else if (r < 0.92) acts.push({ op: 'read', room })
      else acts.push({ op: 'pause', ms: Math.floor(rnd() * 60) })
    }
    // Read one room at the end, so some counts are 0 and some are not.
    acts.push({ op: 'read', room: mine[0] })
    fs.writeFileSync(path.join(dir, `actions-${c}.jsonl`), acts.map((a) => JSON.stringify(a)).join('\n') + '\n')
  }
}

if (import.meta.filename === process.argv[1]) {
  gen(process.argv[2] ?? '.', Number(process.argv[3] ?? 7), Number(process.argv[4] ?? 60))
  console.log('ok gen')
}
