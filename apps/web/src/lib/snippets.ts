/** One API call, written in the languages people use. Every line here is run against a server by e2e/snippets.cjs. */
export type Call = { method: string; url: string; body?: string; /** A path relative to /api/v1, for the command line. */ path: string }
export const LANGUAGES = ['curl', 'JavaScript', 'Python', 'Go', 'Java', 'C#', 'PHP', 'Ruby'] as const
export type Language = (typeof LANGUAGES)[number]
const TOKEN = 'ks_pat_YOUR_TOKEN', dq = (s: string) => JSON.stringify(s), sh = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`
const rb = (s: string) => dq(s).replace(/#(?=[{$@])/g, '\\#'), php = (s: string) => `'${s.replace(/\\/g, '\\\\').replace(/'/g, "\\'")}'`
export function snippet(l: Language, c: Call) {
  const { method: m, url, body } = c
  switch (l) {
    case 'curl': return [`curl${m === 'GET' ? '' : ` -X ${m}`} ${sh(url)}`, `  -H "Authorization: Bearer ${TOKEN}"`, ...(body ? ['  -H "Content-Type: application/json"', `  -d ${sh(body)}`] : [])].join(' \\\n')
    case 'JavaScript': return `const res = await fetch(${dq(url)}, {\n  method: ${dq(m)},\n  headers: { Authorization: "Bearer ${TOKEN}"${body ? ', "Content-Type": "application/json"' : ''} },${body ? `\n  body: JSON.stringify(${body.replace(/\n/g, '\n  ')}),` : ''}\n})\nif (!res.ok) throw new Error(await res.text())\nconsole.log(res.status === 204 ? "Done" : await res.json())`
    case 'Python': return `import requests\n\nres = requests.request(${dq(m)}, ${dq(url)},\n    headers={"Authorization": "Bearer ${TOKEN}"${body ? ', "Content-Type": "application/json"' : ''}}${body ? `,\n    data=r'''${body.replace(/'''/g, "''\\u0027")}'''.encode()` : ''})\nif not res.ok: raise SystemExit(res.text)\nprint(res.json() if res.content else "Done")`
    case 'Go': return `package main\n\nimport (\n\t"fmt"\n\t"io"\n\t"net/http"${body ? '\n\t"strings"' : ''}\n)\n\nfunc main() {\n\treq, err := http.NewRequest(${dq(m)}, ${dq(url)}, ${body ? `strings.NewReader(${body.includes('`') ? dq(body) : `\`${body}\``})` : 'nil'})\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\treq.Header.Set("Authorization", "Bearer ${TOKEN}")${body ? '\n\treq.Header.Set("Content-Type", "application/json")' : ''}\n\tres, err := http.DefaultClient.Do(req)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tdefer res.Body.Close()\n\tout, _ := io.ReadAll(res.Body)\n\tfmt.Println(res.Status, string(out))\n}`
    case 'Java': return `import java.net.URI;\nimport java.net.http.*;\n\npublic class Call {\n    public static void main(String[] args) throws Exception {\n        var req = HttpRequest.newBuilder(URI.create(${dq(url)})).version(HttpClient.Version.HTTP_1_1)\n            .header("Authorization", "Bearer ${TOKEN}")${body ? '\n            .header("Content-Type", "application/json")' : ''}\n            .method(${dq(m)}, HttpRequest.BodyPublishers.${body ? `ofString(${dq(body)})` : 'noBody()'}).build();\n        var res = HttpClient.newHttpClient().send(req, HttpResponse.BodyHandlers.ofString());\n        System.out.println(res.statusCode() + " " + res.body());\n    }\n}`
    case 'C#': return `using System.Net.Http.Headers;\nusing System.Text;\n\nusing var http = new HttpClient();\nhttp.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", "${TOKEN}");\nvar req = new HttpRequestMessage(new HttpMethod(${dq(m)}), ${dq(url)});${body ? `\nreq.Content = new StringContent(${dq(body)}, Encoding.UTF8, "application/json");` : ''}\nvar res = await http.SendAsync(req);\nConsole.WriteLine($"{(int)res.StatusCode} {await res.Content.ReadAsStringAsync()}");`
    case 'PHP': return `<?php\n$c = curl_init(${php(url)});\ncurl_setopt_array($c, [\n    CURLOPT_CUSTOMREQUEST => ${php(m)},\n    CURLOPT_RETURNTRANSFER => true,\n    CURLOPT_HTTPHEADER => ['Authorization: Bearer ${TOKEN}'${body ? ", 'Content-Type: application/json'" : ''}],${body ? `\n    CURLOPT_POSTFIELDS => ${php(body)},` : ''}\n]);\n$out = curl_exec($c);\necho curl_getinfo($c, CURLINFO_RESPONSE_CODE), ' ', $out, PHP_EOL;`
    case 'Ruby': return `require "net/http"\n\nuri = URI(${rb(url)})\nreq = Net::HTTPGenericRequest.new(${rb(m)}, ${!!body}, true, uri)\nreq["Authorization"] = "Bearer ${TOKEN}"${body ? `\nreq["Content-Type"] = "application/json"\nreq.body = ${rb(body)}` : ''}\nres = Net::HTTP.start(uri.host, uri.port, use_ssl: uri.scheme == "https") { |http| http.request(req) }\nputs res.code, res.body`
  }
}

// ── the description, as far as this page needs it ──
type Schema = Record<string, unknown>
export type Param = { name: string; in: 'path' | 'query' | 'header'; description?: string; schema?: { type?: string | string[]; enum?: string[] } }
type Media = { schema?: Schema; example?: unknown }
export type Operation = { id: string; method: string; path: string; tag: string; summary: string; description?: string; params: Param[]; example?: unknown; hasBody: boolean; file: boolean; answer?: unknown }
type Raw = { operationId: string; tags?: string[]; summary?: string; description?: string; parameters?: Param[]; requestBody?: { content?: Record<string, Media> }; responses?: Record<string, { content?: Record<string, Media> }> }
export type Doc = { paths: Record<string, Record<string, Raw>>; tags: { name: string }[] }
export function operations(d: Doc): Operation[] {
  const order = ['get', 'post', 'patch', 'put', 'delete']
  return Object.entries(d.paths).flatMap(([path, o]) => order.filter((m) => o[m]).map((m) => {
    const r = o[m]!, json = r.requestBody?.content?.['application/json'], answer = Object.entries(r.responses ?? {}).find(([s]) => s.startsWith('2'))?.[1].content?.['application/json']?.example
    return { id: `${m.toUpperCase()} ${path}`, method: m.toUpperCase(), path, tag: r.tags?.[0] ?? '', summary: r.summary ?? '', description: r.description, params: r.parameters ?? [], example: json?.example, hasBody: !!json, file: !!r.requestBody && !json, answer }
  }))
}
/** The address with its blanks filled in. A blank left open keeps its name, so the call still reads. */
export function address(op: Operation, v: Record<string, string>) {
  const path = op.path.replace(/\{(\w+)\}/g, (all, k: string) => (v[k]?.trim() ? encodeURIComponent(v[k].trim()) : all)), q = new URLSearchParams()
  for (const p of op.params) if (p.in === 'query' && v[p.name]?.trim()) q.set(p.name, v[p.name]!.trim())
  const s = q.toString(); return s ? `${path}?${s}` : path
}
/** Which list has a first entry to try the call with: `/boards/{id}/columns` wants a board. */
export function listFor(op: Operation, resources: string[]) {
  const m = op.path.match(/^((?:\/r)?\/([\w-]+))\/\{\w+\}/); if (!m) return null
  const key = m[2]!.replace(/-/g, '_'); if (m[1]!.startsWith('/r/') || resources.includes(key)) return `/r/${key}?limit=1`
  return ({ boards: '/boards', docs: '/r/docs?limit=1', automations: '/automations', items: 'items', files: '/files?limit=1' } as Record<string, string>)[key] ?? null
}
