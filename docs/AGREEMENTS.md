# Agreements: documents people read, negotiate and sign

An **agreement** is a proposal, contract, NDA or form. It is not a second CRM or a second quote: it points at the
company, contact, deal, project and financial document that already exist, and signing it moves those forward.

```
template ─► agreement ─► recipients ─► fields ─► evidence (hash chain) ─► signed PDF + certificate
              │ company · contact · deal · project
              └ document (quote/order/contract) ── signed ⇒ accepted ⇒ project kickoff
```

## Why it is shaped this way
| Decision | Reason |
|---|---|
| One `agreements` table covers the signing and the contract's later life (dates, renewal, notice) | A signed contract is the same thing as the one that was sent. A second table would need syncing. |
| Prices live only in `document_lines` | A pricing table in an agreement renders the linked quote. Totals have one implementation. |
| Sending freezes content, recipients, fields and the quote into a version with a SHA-256 | Everyone signs the same bytes; later edits to the quote can't change what was signed. |
| Evidence is append-only and hash-chained, enforced by a trigger | Tampering is detectable by anyone with the export. |
| Links are stored only as hashes | A database leak doesn't let anyone sign. |
| Signatures are simple electronic signatures | Never claim qualified or advanced signatures, or legal validity, anywhere in the product. |

## Access (module `agreements`)
owner, admin, manager: everything. member: write, but sees only agreements they own, collaborate on (`collaborator_ids`), are a
recipient of (`user_id`), or whose `visibility` is `team`. viewer: read, same row rule. guest: nothing. Row rules apply equally to lists, single
reads, labels, search, `/query`, graph, context, events, SSE, files, MCP and exports. The linked quote's money needs the finance rules too.

## Resources (generic CRUD, ontology, MCP, CLI, import)
- `agreements`: kind(proposal|contract|nda|form|other) title number~ status~ visibility(private|team) format(rich|pdf) content file_id template_id company_id contact_id deal_id project_id document_id owner_id collaborator_ids ordered expires_at reminders{first_days,every_days,max} subject message redirect_url effective_date end_date auto_renew renewal_months notice_days renewal_date~ sent_at~ completed_at~ version~ content_hash~ signed_file_id~ certificate_file_id~ tags
- status: `draft → pending_approval → approved → sent → viewed → partially_signed → completed`; also `declined expired voided`. Completed ones read `active|expiring|ended` as `lifecycle~`, computed from dates.
- `agreement_templates`: name description category format content file_id roles[{key,name,order,auth}] fields settings builtin~ archived
- `agreement_recipients`: agreement_id role(signer|approver|viewer|cc) role_key name email phone contact_id user_id sign_order auth(link|access_code|email_code) status~ sent_at~ viewed_at~ signed_at~ declined_at~ decline_reason~
- `agreement_fields`: agreement_id recipient_id kind label required options default_value value~ page x y w h (fractions of the page, top-left origin) node_id(rich) condition{field_id,op,value} validation{pattern,min,max,message} position
- kinds: signature initials date full_name email company text long_text number phone checkbox radio select multi_select image stamp file payment(reserved, refused)
- `clauses`: name category content content_text locked tags — reusable blocks
- `obligations`: agreement_id title owner_id due_date recurring status(open|done) item_id
- `rooms`: name company_id deal_id welcome owner_id status(open|won|lost|closed) allow_download watermark expires_at · `room_entries`: room_id kind(agreement|document|file|link|note|milestone) ref_id title url body due_date done position

## Endpoints
`GET /agreements/{id}/full` → `{agreement,recipients,fields,document?,events,versions,views,can}`
`POST /agreements/from-template {template_id,title?,company_id?,contact_id?,deal_id?,project_id?,document_id?,recipients:[{role_key,name,email}],values?}`
`POST /agreements/from-document/{document_id}` drafts a proposal around a quote · `POST /agreements/upload` multipart PDF → draft · `POST /agreements/{id}/duplicate` · `POST /agreements/{id}/save-as-template`
`PUT /agreements/{id}/recipients [..]` · `PUT /agreements/{id}/fields [..]` replace, drafts only · `GET /agreements/{id}/check` → `{ready,problems:[{code,message,field_id?,recipient_id?}]}`
`GET /agreements/{id}/preview.pdf` · `GET /agreements/{id}/signed.pdf` · `GET /agreements/{id}/certificate.pdf`
`POST /agreements/{id}/request-approval {approver_ids,note?}` · `approve|reject {note?}` · `send {subject?,message?,silent?}` · `remind {recipient_id?}` · `void {reason}` · `extend {expires_at}` · `revise` (new draft version; old links die)
`POST /agreements/{id}/recipients/{rid}/link` → fresh `{url}`, the old one stops working · `.../reassign {name,email}` · `.../in-person` → `{url}` short-lived
`GET /agreements/{id}/events` · `GET /agreements/{id}/verify` → `{valid,broken_at?,content_hash_ok,signed_file_ok}` · `GET /agreements/{id}/versions/{n}` · `GET /agreements/{id}/compare?from&to` → text diff
`POST /agreement-templates/{id}/bulk-send {rows:[{recipients,values}],dry_run?}` ≤500 → per-row result · `POST|DELETE /agreement-templates/{id}/public-link`
`GET /agreements/summary` → counts by status, waiting on me, waiting on others, expiring, median time to sign
`PUT /rooms/{id}/share {password?,expires_at?}` → `{url}` · `GET /rooms/{id}/activity`

Public, rate-limited, no session: `GET /public/sign/{token}` · `POST .../unlock {code}` · `.../send-code` · `.../view {pages:{n:ms}}` · `PUT .../fields {id:value}` (saves progress) · `POST .../files` · `POST .../finish {consent:true,signature:{method:typed|drawn|uploaded,…}}` · `.../decline {reason}` · `.../delegate {name,email,reason}` · `GET .../file.pdf` · `GET|POST /public/agreement-forms/{token}` · `GET /public/rooms/{token}` · `POST .../unlock|view|comment`

## Rules that must hold
1. A signer sees and changes only their own fields; other recipients' values appear only after those people finish.
2. With `ordered`, only the lowest unfinished order group has working links; equal orders act in parallel.
3. `finish` locks the agreement row, validates every visible required field, needs explicit consent, and records time, IP, user agent, auth method and the hash shown. Two people finishing at once both count and completion happens exactly once.
4. Completion, in one transaction: evidence, status, `business::documents::public_decision(accepted)` when a quote is linked, then a job (retryable, idempotent) for the PDF, certificate and mails.
5. A quote linked to a sent agreement can't be edited; voiding or declining the agreement releases it.
6. Links carry ≥128 bits, are single-recipient, die on void, revise, reassign, expiry and completion (a completed link only shows the signed copy). Wrong codes lock after 5 tries.
7. Uploads: PDF, PNG, JPEG by content, ≤25 MB; malformed or encrypted PDFs are refused with a clear message. Signer HTML is never rendered as HTML.
8. Every external send from MCP needs `confirm: true`.

## One context for people and agents
`GET /context/{type}/{id}` → `{record,labels,links:[{key,name,items}],open:[…],agreements:[…],money?,people,recent,actions:[{name,method,path,why_not?}]}` — everything connected to a record that the caller may see, and what can be done next. The MCP tool `get_context` returns the same.
Record pages for companies, deals and projects show the same thing under **Everything**.

## In the interface
Navigation is grouped by the job, not by the tool: **Home** (what needs me: tasks, approvals, signatures, overdue invoices) · **Work** · **Clients** (companies, deals, agreements, rooms) · **Delivery** (projects, planner, time) · **Money** · **Insight**. People only see groups their role can open.
Screens: agreements list (saved filters: mine, waiting on me, waiting on others, expiring) · editor (content, variables, clauses, live quote table, recipients, fields) · PDF field placer · send dialog with readiness check · tracking page (timeline, page views, evidence) · templates · clauses · contract calendar · rooms · public signing (phone first, step x of n) · public room · public form.
Variables: `{{company.name}}`, `{{contact.email}}`, `{{deal.value}}`, `{{document.total}}`, `{{org.name}}`, `{{today}}`, `{{custom.<key>}}`; unresolved ones block sending.
