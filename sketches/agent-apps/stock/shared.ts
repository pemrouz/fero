// What the servers, the clients and the check share.
export const PROJECT = 'stock'
export const HOSTS = ['127.0.0.1:47421', '127.0.0.1:47422', '127.0.0.1:47423']
/** An item is on the low-stock list while its stock is under this. */
export const LOW = 5
/** How long a worker's claim on a job holds before another worker may take the job. */
export const LEASE_MS = 2000
/** How long a job takes to work. */
export const WORK_MS = 150
