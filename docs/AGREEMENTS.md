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
| Keystead makes simple signatures and seals the file; stronger levels come from a connected provider | Laws reserve the stronger tier for approved providers. `docs/COMPLIANCE.md` is part of this contract. |

## Access (module `agreements`)
owner, admin, manager: everything. member: write, but sees only agreements they own, collaborate on (`collaborator_ids`), are a
recipient of (`user_id`), or whose `visibility` is `team`. viewer: read, same row rule. guest: nothing. Row rules apply equally to lists, single
reads, labels, search, `/query`, graph, context, events, SSE, files, MCP and exports. The linked quote's money needs the finance rules too.

## Resources (generic CRUD, ontology, MCP, CLI, import)
- `agreements`: kind(proposal|contract|nda|form|other) title number~ status~ visibility(private|team) format(rich|pdf) content file_id template_id company_id contact_id deal_id project_id document_id owner_id collaborator_ids ordered expires_at reminders{first_days,every_days,max} subject message redirect_url effective_date end_date auto_renew renewal_months notice_days renewal_date~ sent_at~ completed_at~ version~ content_hash~ document_type(general|employment|nda|sales|consumer|lease|real_estate|guarantee|power_of_attorney|will|family|loan|government|health|other) governing_law(ISO country, optional region) language signature_level(simple|advanced|qualified) level_achieved~ provider_id signed_file_id~ certificate_file_id~ tags
- status: `draft → pending_approval → approved → sent → viewed → partially_signed → completed`; also `declined expired voided`. Completed ones read `active|expiring|ended` as `lifecycle~`, computed from dates.
- `agreement_templates`: name description category format content file_id roles[{key,name,order,auth}] fields settings builtin~ archived
- `agreement_recipients`: agreement_id role(signer|approver|viewer|cc) role_key name email phone contact_id user_id sign_order auth(link|access_code|email_code|sms_code|account) country language meaning(signed|approved|witnessed|reviewed|acknowledged) consent~{version,language,at,opened_document} status~ sent_at~ viewed_at~ signed_at~ declined_at~ decline_reason~
- `agreement_fields`: agreement_id recipient_id kind label required options default_value value~ page x y w h (fractions of the page, top-left origin) node_id(rich) condition{field_id,op,value} validation{pattern,min,max,message} position
- kinds: signature initials date full_name email company text long_text number phone checkbox radio select multi_select image stamp file payment(reserved, refused)
- `signing_providers` (admin; secrets sealed, never returned): name kind(csc) base_url client_id levels country status~ · `disclosures`: language version text reviewed_by active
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
`GET /agreements/{id}/events` · `GET /agreements/{id}/verify` → `{valid,broken_at?,content_hash_ok,signed_file_ok,seal:{ok,certificate,self_made,covers_whole_file},timestamp?:{ok,at,authority}}` · `GET /agreements/{id}/versions/{n}` · `GET /agreements/{id}/compare?from&to` → text diff
`POST /agreement-templates/{id}/bulk-send {rows:[{recipients,values}],dry_run?}` ≤500 → per-row result · `POST|DELETE /agreement-templates/{id}/public-link`
`GET /agreements/summary` → counts by status, waiting on me, waiting on others, expiring, median time to sign
`PUT /rooms/{id}/share {password?,expires_at?}` → `{url}` · `GET /rooms/{id}/activity`

`GET /jurisdictions` · `GET /agreements/{id}/check` also returns `fit:[{place,severity:info|caution|stop,text,reference,url,basis,checked}]` · `GET|PUT /org/signing` seal certificate (PKCS#12 import), timestamp service, IP keeping, SMS gateway · `POST /public/verify` multipart PDF → the same result as verify, file not kept

Public, rate-limited, no session: `GET /public/sign/{token}` · `POST .../unlock {code}` · `.../send-code` · `.../view {pages:{n:ms}}` · `PUT .../fields {id:value}` (saves progress) · `POST .../files` · `POST .../finish {consent:true,signature:{method:typed|drawn|uploaded,…}}` · `.../decline {reason}` · `.../withdraw-consent` · `.../another-way {message?}` · `.../delegate {name,email,reason}` · `GET .../file.pdf` · `GET|POST /public/agreement-forms/{token}` · `GET /public/rooms/{token}` · `POST .../unlock|view|comment`

## Rules that must hold
1. A signer sees and changes only their own fields; other recipients' values appear only after those people finish.
2. With `ordered`, only the lowest unfinished order group has working links; equal orders act in parallel.
3. `finish` locks the agreement row, validates every visible required field, needs explicit consent, and records time, IP, user agent, auth method and the hash shown. Two people finishing at once both count and completion happens exactly once.
4. Completion, in one transaction: evidence, status, `business::documents::public_decision(accepted)` when a quote is linked, then a job (retryable, idempotent) for the PDF, certificate and mails.
5. A quote linked to a sent agreement can't be edited; voiding or declining the agreement releases it.
6. Links carry ≥128 bits, are single-recipient, die on void, revise, reassign, expiry and completion (a completed link only shows the signed copy). Wrong codes lock after 5 tries.
7. Uploads: PDF, PNG, JPEG by content, ≤25 MB; malformed or encrypted PDFs are refused with a clear message. Signer HTML is never rendered as HTML.
8. Every external send from MCP needs `confirm: true`.

## How the engine works
- **Who sees what** is decided by the database: restrictive `readers` policies (migration 0006) apply to every query, so lists, labels, search, `/query`, graph, SSE, files and MCP can't differ. Prices additionally need finance.
- **Order of locks**: the agreement row first, then the quote. Everything that changes state starts with `access::lock` or `access::edit`.
- **Signing**: the link (stored hashed) opens the door; `access_code`, `email_code`, `sms_code` or `account` (password plus second factor, signed in as that person) unlock it. The document must have been opened, and the consent wording agreed to must be the one shown (`disclosure_version`). Answers in progress live in `agreement_progress` and are nobody's business until the person finishes.
- **Answers and signatures**: a signature is stored as `{method,text|file_id}`; public payloads add `text` and `image` to a field. Variables of the text are in `agreements.variables` and written `{{custom.name}}`.
- **Evidence** entries hash the previous hash, time, kind, data and salted hashes of personal values, so a name can be erased and the chain still verifies. `verify` also compares versions, answers and files with what the chain recorded.
- **Afterwards** `agreement_jobs` builds the signed copy and certificate, mails them, and starts the project when `kickoff` is `{create_project:true,template_id?,with_tasks?,with_bookings?,billing?:fixed|time_materials,maximum?}`; all of it is chosen under Details. If the project can’t be started, the owner is told once and it is tried again. Jobs can run twice without doing anything twice.
- **Providers**: `finish` answers `{state:"provider",provider_url}`. The person signs in there, comes back to `/public/signing-callback`, approves the hash of the file with their answers on it, and returns to `/sign/{token}?provider=done|failed&message=…`. Until then nothing is recorded. The level is read from the certificate; one that is too weak is refused. If someone else signed in between, the person approves again, because the file has changed.
- **Public forms** need exactly one role besides `us`. The document goes to the address typed in, never into the answer.
- **Rooms** show agreements and files, never a signing link: a shared address must not carry one person's signature. Drafts don't show.
- **MCP**: tools that reach people outside have a `confirm` argument; without `true` nothing happens (`bulk_send_agreements` allows `dry_run`).
- **Limits**: a quote is out for signature once; 25 MB per file; 500 rows per bulk send; no revocation data in the seal; no trust list, so an issuer is named but not vouched for.

## One context for people and agents
`GET /context/{type}/{id}` → `{record,labels,links:[{key,name,items}],open:[…],agreements:[…],money?,people,recent,actions:[{name,method,path,why_not?}]}` — everything connected to a record that the caller may see, and what can be done next. The MCP tool `get_context` returns the same.
Record pages for companies, deals and projects show the same thing under **Everything**.

## In the interface
Navigation is grouped by the job, not by the tool: **Home** (what needs me: tasks, approvals, signatures, overdue invoices) · **Work** · **Clients** (companies, deals, agreements, rooms) · **Delivery** (projects, planner, time) · **Money** · **Insight**. People only see groups their role can open.
Screens: agreements list (saved filters: mine, waiting on me, waiting on others, expiring) · editor (content, variables, clauses, live quote table, recipients, fields) · PDF field placer · send dialog with readiness check · tracking page (timeline, page views, evidence) · templates · clauses · contract calendar · rooms · public signing (phone first, step x of n) · public room · public form.
Variables: `{{company.name}}`, `{{contact.email}}`, `{{deal.value}}`, `{{document.total}}`, `{{org.name}}`, `{{today}}`, `{{custom.<key>}}`; unresolved ones block sending.


## Who builds what
`crates/paper` is a plain library without a database: rendering, PDF overlay, sealing, timestamps, checking, provider client. The engine (`crates/server/src/agreements`) owns state, access and evidence. `crates/server/src/privacy` owns requests, erasure, retention, holds, register and breaches.
Types are in `crates/paper/src/types.rs`; nothing in it opens a file or a connection.
```rust
// crates/paper
pub fn render(doc: &Doc, brand: &Brand) -> Result<Rendered>;                // {pdf, fields:[{id,page,x,y,w,h}]}: tagged PDF, any script, same input ⇒ same bytes
pub fn certificate(c: &Certificate, brand: &Brand) -> Result<Vec<u8>>;      // evidence as pages; labels in 14 languages (`label`)
pub fn inspect(pdf: &[u8]) -> Result<PdfInfo>;                              // pages {w,h,rotation}, encrypted, signed, active (scripts), form fields; refuses malformed
pub fn overlay(pdf: &[u8], marks: &[Mark]) -> Result<Vec<u8>>;              // fractions of the page as seen, first page is 1; only ever adds to the file
pub fn merge(parts: &[&[u8]]) -> Result<Vec<u8>>;                           // refuses a signed first file
pub fn image_info(bytes: &[u8]) -> Result<(u32, u32)>;                      // really decodes PNG/JPEG
pub fn missing_glyphs(text: &str) -> Vec<char>; pub fn add_fonts(dir: &Path) -> Result<usize>;
pub async fn seal(pdf: &[u8], signer: &dyn Signer, tsa: Option<&Tsa>, info: &SealInfo) -> Result<Vec<u8>>; // PAdES, incremental update
pub fn prepare(pdf, chain, algorithm, info) -> Result<Prepared>;            // the two halves of seal, for approval elsewhere in between
pub async fn finish(p: &Prepared, signature: &[u8], tsa: Option<&Tsa>) -> Result<Vec<u8>>;
pub fn verify(pdf: &[u8]) -> Result<Vec<SealReport>>; pub fn intact(reports: &[SealReport]) -> bool;
pub fn self_made(org: &str) -> Result<Identity>; pub fn from_pkcs12(bytes: &[u8], password: &str) -> Result<Identity>; // Identity::to_bytes is secret
pub struct Csc { .. }                                                       // provider API v2 over the caller's `Http`; `Csc::signer` gives a Signer
```

### How paper works
- **Pages** come from the Typst compiler with one fixed template (`src/template.typ`). Text travels as data (`sys.inputs`), never as source, and the compiler gets no files, packages, network or clock.
- **Fonts** are in the binary (about 13 MB, OFL, `crates/paper/fonts/README.md`): Noto Sans for Latin, Greek, Cyrillic, Arabic, Hebrew, Thai, nine Indian scripts, Armenian, Georgian, Ethiopic, Khmer, Lao and Myanmar; one Chinese/Japanese/Korean file cut down to about 11,000 characters plus all Hangul, with each language's own shapes. Rarer characters need a complete Noto Sans CJK in a folder given to `add_fonts`; `missing_glyphs` finds them before sending. CJK has one weight, so bold prints regular.
- **Marks** keep the uploaded bytes and add to the end. On a file that is already signed they become locked annotations: the earlier signature still holds for its own part, but strict checkers call this a later change. Put all marks on first where possible.
- **Sealing** is PAdES B-B, or B-T with a timestamp. No revocation data is stored (B-LT/B-LTA), so a certificate withdrawn later isn't noticed.
- **Checking**: ask `intact`. `ok` alone says a signature holds for *its* bytes; only `covers_whole_file` on the last one says nothing was added. There is no trust list: `declares` is what a certificate says about itself. A stripped timestamp leaves a valid seal without one, so compare with what was recorded at sealing.
- **Limits**: files 100 MB, unpacked 200 MB, 15 s, 5,000 pages, 50 signatures; text 2 MB, 12 levels deep; pictures 10 MB and 40 million pixels.
- **Provider**: hashes only, https only, PKCE. `Credential.level` is read from the certificate's QcStatements: qualified needs a qualified certificate, a key in a qualified device and the signature type; seals and certificates under another country's law give nothing. `finish` refuses a signature that doesn't fit the certificate.
