// Plays twenty devices that send 2,000 readings a second together. Type stop to end.
import readline from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fero } from '../../server/index.ts'

const names = ['oven', 'heater', ...Array.from({ length: 18 }, (_, i) => `lamp-${i + 1}`)]
const hosts = ['127.0.0.1:26451', '127.0.0.1:26452', '127.0.0.1:26453']
const link = await fero.connect('market')
const readings: any = await fero('readings', { hosts })

let answered = 0, failed = 0, stopping = false
/** The units answered, by device and minute: what the servers must have counted. */
const sent: Record<string, number> = {}

const send = async (device: string) => {
  const reading = { units: 1 + Math.floor(Math.random() * 3), at: Date.now() }
  try {
    await readings.data[device].set(reading)
    answered++
    const key = `${device} ${new Date(reading.at).toISOString().slice(0, 16)}`
    sent[key] = (sent[key] ?? 0) + reading.units
  } catch (e: any) {
    failed++
    console.log(`a reading failed: ${e.code}, ${e.outcome}. ${e.hint}`)
  }
}

const telling = setInterval(() => { console.log(`answered ${answered}, failed ${failed}`) }, 1000)
readline.createInterface({ input: process.stdin }).on('line', (line) => { stopping ||= line === 'stop' })

// Five readings a device in each round. The next round waits for the answers, so few writes ever wait.
while (!stopping) {
  await Promise.all([...names, ...names, ...names, ...names, ...names].map(send).concat(sleep(50)))
}
clearInterval(telling)
for (const key of Object.keys(sent).sort()) console.log(`sent ${key}: ${sent[key]}`)
console.log(`the end: answered ${answered}, failed ${failed}`)
link.close()
process.exit(0)
