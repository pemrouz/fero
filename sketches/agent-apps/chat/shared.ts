// What the servers, clients, check and view share.
export const PROJECT = 'chat'
export const HOSTS = ['127.0.0.1:47431', '127.0.0.1:47432', '127.0.0.1:47433']
export const RESOURCES = ['rooms', 'members', 'reads', 'feed']
export const VIEW_PORT = 47439

/** Orders two record versions (text, as acks and deriver entries give them): shorter first, then
 *  as text. Seen: '11', '13', ..., '19', '1B', '1D': a length digit, then base-32 digits. ''
 *  (no version) is before all. */
export const byV = (a: string, b: string): number =>
  a.length !== b.length ? a.length - b.length : a < b ? -1 : a > b ? 1 : 0
