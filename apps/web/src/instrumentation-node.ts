import { Server } from 'node:http'
import { stamp } from './lib/visitor'
// Next's rewrites forward headers as they arrive and can't see the socket, so visitors are identified here, before routing.
const secret = process.env.PROXY_SECRET, hops = Math.max(0, Number(process.env.TRUSTED_PROXIES) || 0), emit = Server.prototype.emit
Server.prototype.emit = function (this: InstanceType<typeof Server>, event: string | symbol, ...args: any[]) {
  if (event === 'request' || event === 'upgrade') stamp(args[0].headers, args[0].socket?.remoteAddress, secret, hops)
  return emit.call(this, event, ...args)
} as typeof emit
