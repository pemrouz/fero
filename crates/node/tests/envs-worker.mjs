// The worker of envs.mjs: it starts the process's server through server/line.ts, as a worker's
// JavaScript would, tells the main thread whether it got the take room's view, and stays until
// it is ended.
import { parentPort, workerData } from 'node:worker_threads'
import { startLine, lineRoom } from '../../../server/line.ts'

startLine(workerData, () => {})
parentPort.postMessage({ room: lineRoom() !== null })
