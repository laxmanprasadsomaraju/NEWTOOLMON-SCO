/** Runs once at start. Only the Node server has sockets to look at; the edge bundle must not even see the import. */
export async function register() {
  if (process.env.NEXT_RUNTIME === 'nodejs') await import('./instrumentation-node')
}
