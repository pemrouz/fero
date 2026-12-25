// The heap a kept text costs, read by codec-num.test.ts in a process of its own: 20,000 texts
// of 20 ASCII bytes read through readText once it is warm, bytes a text printed. Run with
// --expose-gc.
import { readText, putText } from '../src/codec/text.ts'
import { Reader } from '../src/codec/num.ts'
import { write } from './bytes.ts'

const gc = (globalThis as { gc?: () => void }).gc!
const n = 20_000
const raw: Uint8Array[] = []
for (let i = 0; i < n; i++) raw.push(write((w) => putText(w, `user${String(i).padStart(8, '0')}@host.io`)))
// warm first, as a client that has read for a while: a cold read and a warm one keep texts apart
for (let r = 0; r < 3; r++) for (let i = 0; i < n; i++) readText(new Reader(raw[i] as Uint8Array))
let kept: string[] | null = new Array(n)
for (let i = 0; i < n; i++) kept[i] = readText(new Reader(raw[i] as Uint8Array))
if (kept[7] !== 'user00000007@host.io') throw new Error(`read ${kept[7]}`)
gc()
gc()
const held = process.memoryUsage().heapUsed
kept = null
gc()
gc()
// the heap with the texts held, less the heap once they are let go
console.log(((held - process.memoryUsage().heapUsed) / n).toFixed(1))
