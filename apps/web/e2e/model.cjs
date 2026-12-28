// A stand-in for a model provider, for trying the assistant without one: it speaks the OpenAI interface and follows a small script,
// but the figures in its answers come from what the tools returned. Never for real use.
//   node apps/web/e2e/model.cjs [port]    the engine needs AI_PRIVATE_HOSTS=127.0.0.1:<port>
const http = require('node:http')
const parse = (s) => { try { return JSON.parse(s) } catch { return null } }
const data = (m) => parse(/<data>([\s\S]*)<\/data>/.exec(m?.content ?? '')?.[1] ?? '')
const board = (change) => ({ name: 'Deals by stage', description: 'What is in each stage, and what it is worth', start_with: {}, filters: [], widgets: [
  { type: 'number', title: 'Deals', w: 6, h: 2, settings: { query: { source: 'deals', measure: { agg: 'count' } } } }, { type: 'number', title: 'Their value', w: 6, h: 2, settings: { query: { source: 'deals', measure: { agg: 'sum', field: 'value' } } } },
  { type: change ? 'hbar' : 'bar', title: 'Value by stage', w: 12, h: 4, settings: { query: { source: 'deals', measure: { agg: 'sum', field: 'value' }, group_by: 'stage_id' } } }] })
/** What to say or call next, from the question and what was called since. */
function next(messages) {
  const at = messages.findLastIndex((m) => m.role === 'user'), q = (/<question>([\s\S]*)<\/question>/.exec(messages[at]?.content ?? '')?.[1] ?? messages[at]?.content ?? '').trim(), since = messages.slice(at + 1).filter((m) => m.role === 'tool'), got = data(since.at(-1)), call = (name, args) => ({ call: { name, args } })
  // A formula from a sentence: the first answer names a field that isn't there, as a model may, and is put right when told.
  if (parse(q)?.that_does_not_work) return { say: '{"name": "Days it takes", "formula": "DATE_DIFF({start_date}, {due_date}, \\"days\\")", "kind": "number"}' }
  if (parse(q)?.wanted) return { say: /weather/i.test(q) ? '{"cannot": "Nothing here tells the weather."}' : 'Here it is: {"name": "Days it takes", "formula": "DATE_DIFF({begins}, {due_date}, \\"days\\")", "kind": "number"}' }
  if (/overdue/i.test(q)) {
    if (!since.length) return call('invoices_to_chase', {}); const l = Object.values(got ?? {}).filter(Array.isArray).flat().filter((x) => x?.number && x.id && Number(x.days_late) > 0)
    return { say: l.length ? `These invoices are overdue [S1]:\n\n| Invoice | Days late |\n|---|---|\n${l.slice(0, 5).map((x) => `| [${x.number}](document:${x.id}) | ${x.days_late} [S1] |`).join('\n')}` : 'No invoice is overdue [S1].' }
  }
  if (/clients|companies/i.test(q)) { if (!since.length) return call('list_records', { resource: 'companies', limit: 5 }); return { say: `There are ${got?.total} companies [S1]. The first ones:\n\n${(got?.data ?? []).map((x) => `- [${x.name}](company:${x.id})`).join('\n')}${/guess/i.test(q) ? '\n\nTogether they are worth about 98,765,431.' : ''}` } }
  if (/dashboard|chart|lying/i.test(q)) return since.length ? { say: 'Here it is, with your figures. Say what should be different, or keep it.' } : call('show_dashboard', board(/lying/i.test(q)))
  const as = /^rename (.+) to (.+)$/i.exec(q); if (as) { if (!since.length) return call('list_records', { resource: 'companies', q: as[1], limit: 1 }); if (since.length === 1) return call('use_tool', { name: 'update_record', args: { resource: 'companies', id: got?.data?.[0]?.id, data: { name: as[2] } } }); return { say: 'I asked you to confirm it. Nothing has changed yet.' } }
  if (/slowly/i.test(q)) return { say: 'One word after the other. '.repeat(60), slow: 60 }
  return { say: 'OK' }
}
exports.start = (port, host = '127.0.0.1') => new Promise((done, fail) => {
  const seen = [], server = http.createServer(async (req, res) => {
    let body = ''; for await (const c of req) body += c; const b = parse(body) ?? {}; seen.push({ path: req.url, key: req.headers.authorization, body: b })
    if (req.url.endsWith('/models')) return res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ object: 'list', data: [{ id: 'stand-in', object: 'model' }] }))
    const { say, call, slow } = next(b.messages ?? []), chunk = (delta, finish_reason = null) => res.write(`data: ${JSON.stringify({ id: 'c', object: 'chat.completion.chunk', model: b.model, choices: [{ index: 0, delta, finish_reason }] })}\n\n`)
    res.writeHead(200, { 'content-type': 'text/event-stream' }); let open = true; res.on('close', () => { open = false })
    if (call) chunk({ tool_calls: [{ index: 0, id: `call_${seen.length}`, type: 'function', function: { name: call.name, arguments: JSON.stringify(call.args) } }] }); else for (const w of say.split(/(?<= )/)) { if (!open) return; chunk({ content: w }); if (slow) await new Promise((r) => setTimeout(r, slow)) }
    chunk({}, call ? 'tool_calls' : 'stop'); res.write(`data: ${JSON.stringify({ id: 'c', choices: [], usage: { prompt_tokens: Math.ceil(body.length / 4), completion_tokens: 60 } })}\n\n`); res.end('data: [DONE]\n\n')
  }); server.on('error', fail); server.listen(port, host, () => done({ seen, stop: () => { server.closeAllConnections(); server.close() } }))
})
/** Where the engine finds it: `AI_HOST` is an address of this machine as the engine sees it. */
exports.port = Number(process.env.AI_PORT) || 8095
exports.address = `http://${process.env.AI_HOST ?? '127.0.0.1'}:${exports.port}/v1`
exports.listen = () => exports.start(exports.port, process.env.AI_HOST ? '0.0.0.0' : '127.0.0.1')
if (require.main === module) exports.start(Number(process.argv[2]) || exports.port).then(() => console.log(`A stand-in for a model at ${exports.address}`))
