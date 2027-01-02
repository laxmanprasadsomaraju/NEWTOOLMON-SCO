# Log

## [2026-12-28] rates | What a person costs and is sold for has a first day
A price is a row that counts from its day until the next one, so nothing logged, billed or approved has to be protected from a change. The profile keeps showing today's cost and price and can still be written; writing it sets a price from today. Whoever never had a price gets one for all time with the first, as before.

## [2026-12-28] rates | One ladder, and a story that must agree with it
Agreed on the project, the client's card, the default card, the person, their role, their level. On a card person, role, level, type of work, in that order. One percentage comes off, never several, and nothing comes off an agreed price. The price is found by one SQL function for speed; why it applies is told by another. A test throws four hundred made-up cases at both, because they could drift apart.

## [2026-12-28] rates | A salary is forgotten unless somebody ticks the box
Working a cost out needs a salary for a minute. It is only stored when asked for, sealed, for owners, admins and people given all of finance by name. Managers may work a cost out but not read a kept salary, agents never can, and each look is in the security log.

## [2026-12-28] context | Agents draft the context, people agree to it
Tools and commands exist for the guided start and for many changes at once. A call that certifies, alone or among others, is refused as something only people do, before any of it runs. An agent reads a text with its own model, so it can't ask for the organisation's; drafting needs create rights although it keeps nothing, because a draft is only of use to somebody who may write. More than ten changes wait for a yes that lists every one.

## [2026-12-28] context | A guided start writes a file, not the context
The answers of the guided start, and a text read with or without the assistant, become an ordinary context file. It goes through the same preview, choice and history as every import, so there is one way in, nothing is kept by asking, and all of it stays unconfirmed until a person certifies it. The provider sees the text and the names of tables; its answer is taken apart field by field, never used as it is.

## [2026-12-28] context | One picture, two kinds of links
The map under Context draws our tables and those of other systems. A link between two of our kinds of things is a link type and goes through the data model with its preview; one that ends outside is a described link. A link from a field or a board column is only shown, because it changes where that field is.
## [2026-12-27] time | The timesheet asks twice who may see a row
Work without hours is looked up as the person whose timesheet it is, and again as whoever reads it; a row needs both. So a manager doesn't learn of a private board through somebody's timesheet, and nobody is offered a task they couldn't open. Hiding a row is a setting of the person and never applies to others looking at the same week.

## [2026-12-27] time | One answer to whether time is billable
`time::billable` decides from the project first, then the type of work, and says why. Creating an entry and `GET /time/defaults` both use it, so the screen can't promise something else than what is saved. The dialogs send `billable` only once somebody ticked it.

## [2026-12-25] history | An old version is read with today's rights
Whoever may change a page may not have been there when it showed something else. So a version that names a record or board they may not open comes without its content, and restoring it is refused: the restored page would tell them. Names typed as text (colour keys, titles) can't be checked, so people limited to certain clients find only their own changes and the state right before them.

## [2026-12-25] share | Websites for embedding are exact
No `*.example.com`: whoever gets a subdomain later would get the figures with it.

## [2026-12-25] exports | Files are made by the engine
A picture of the screen has no text to search and needs a browser. The engine draws charts itself (`crates/charts`) by the rules in `docs/CHARTS.md`, so PDF, Excel and pictures also work for tools, the command line and mail. Both sides answer the same cases in `rules.json`; a rule changed on one side only fails a test.

## [2026-12-25] exports | A link to a file opens for one person
The key is kept as a hash, works for 15 minutes and only for whoever asked, signed in. An agent passes it on; nobody else can use it.

## [2026-12-25] dashboards | Versions are written when the transaction ends
Handlers only say `versions::touch`. So twenty moved widgets are one version, and a change that fails leaves none. Access, schedules and links are no part of a version: going back never opens anything again.

## [2026-12-25] share | A visitor's data is cut, not hidden
What a table's view, hidden columns or colour keys would give away is removed in `figures::only_shown` before the answer leaves. Hiding it in the page would still have sent it.

## [2026-12-24] sso | A provider's word counts in its own organisation only
Whoever runs an organisation's provider can make it say anything. So single sign-on never opens another organisation, never picks an account by an address outside that organisation's DNS-verified domains, and never brings in an account from outside whose owner hasn't proven the address (a password reset followed by a full sign-in). Accepting an invitation proves nothing: the inviter sees the link.

## [2026-12-24] sso | Which organisation, not which person, limits a session
A session from a provider carries `sso_org` and can't switch organisation or change the account itself. Policy is asked for on every request through `org_gate()`, so a rule works at once and not at the next sign-in.

## [2026-12-24] security-log | Entries are chained at commit
Each entry carries a keyed hash of itself and the one before. Lines wait in `Tx.log` and are written last, so the per-organisation head row is locked for a moment only and never in between other locks. Cutting off the end can't be noticed from the database alone; that is what the copy to another system is for.

## [2026-12-24] sso | No SAML of our own
XML signature checking is where such code goes wrong, and there was no mature, permissively licensed crate for it. The optional sign-in server (compose profile `sso`) translates SAML and LDAP to OpenID Connect, the only thing the engine speaks.

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.

## [2026-12-23] import | Imports never credit work to the wrong person
A time entry or expense whose person isn't a member fails instead of being saved: the column's default is the current user, so leaving it empty would credit the importer. The People step of the mapping resolves it.

## [2026-12-23] import | The source name is part of a record's identity
`external_ids` are keyed by source, so a file must get the same source whether it was picked by hand or detected, and a tool's file export and live import share one. Otherwise importing twice duplicates everything.

## [2026-12-23] import | Imported comments skip the event spine
They are written with their original author and time. Emitting events would notify people about years of old discussion.

## [2026-12-23] mcp | Tools re-enter the router
A tool call is an ordinary request with the caller's own credentials, made in-process. Permissions can't drift from REST, and a read-only token stays read-only.
## [2026-12-23] documents | One path for every state change
Status rules live in the CRUD hooks and the action endpoints are ordinary updates, so `PATCH status` can't get round them. The number is drawn last and in the same transaction: a refused or rolled-back send never leaves a gap.

## [2026-12-23] conversions | What is left to bill is derived, never stored
Each line points at the line it came from. Conversions of one family take an advisory lock and add up live descendants, so voiding or deleting a document frees its share without bookkeeping.

## [2026-12-23] permissions | Hidden means absent
Commercial fields are removed from rows, labels, schema, filters, sorting, queries and event data. Refusing to sort or filter matters as much as not showing: otherwise the value can be found by halving.

## [2026-12-23] reports | One definition of project money
`project_financials` in 0003 is the only place that defines revenue, cost and margin; the project page and every report read it. Change it there or the numbers stop agreeing.

## [2026-12-23] boards | Restricted columns are enforced where cells leave the server
Values pass through `Column.visible` (this caller) or `is_restricted` (event log, forms, saved templates). A formula reading a hidden column returns an error, not a number. Any new output of cells must use one of the two.

## [2026-12-23] boards | Finished sprints keep their items
Completing a sprint copies open items onward but leaves its own rows, because reports are rebuilt from them and the event log.

## [2026-12-23] automations | The actor is the system, the authority is the author
Automations run as the organisation's system identity, so rights are checked when they are saved. Records and docs are additionally written with the rights the author has at that moment (`run_as`): people change role or leave, and finance data must not stay reachable through an old automation.

## [2026-12-23] automations | One transaction per event
An event is claimed, matched and marked processed in the transaction that holds its effects, so a crash repeats all of it or none. `dedupe_key` covers dates and schedules, which have no event. Each action has a savepoint; the first failure ends the chain and keeps what was done.

## [2026-12-23] automations | Dry runs are real runs, rolled back
A separate preview path would drift from what the actions really do.

## [2026-12-23] sharing | Public payloads are built field by field
Never `to_jsonb(row)` minus some keys: a column added later would leak. Same reason webhooks are redacted with their creator's rights.

## [2026-12-23] egress | User-supplied addresses go through crate::egress only
It resolves once, checks every address and pins the connection. A plain `reqwest` call would be open to DNS rebinding and redirects into the private network.

## [2026-12-23] docs | Conflicts are detected with If-Match
Autosave from two tabs otherwise overwrites silently. Without the header there is no check, so simple API clients keep working.

## [2026-12-23] compliance | One two-tier signing model for every country
Laws differ in detail but share a shape: plain signatures count on their evidence, a stronger tier needs an approved provider. The product makes sealed simple signatures and hands off for more. Rules live in data with their source and whether the text was read (`docs/COMPLIANCE.md`).

## [2026-12-23] privacy | One map of personal data
`privacy/map.rs` names every column that can hold personal data. Find, export and erase are generated from it, and `tests/privacy_map.rs` fails for a table or column that isn't in it. A new table goes into the map, or into `NOTHING` if it holds none.

## [2026-12-23] privacy | The preview is the real thing, rolled back
Erasing and its preview run the same code. A separate estimate would drift from what happens.

## [2026-12-23] privacy | Members are replaced, not deleted from history
Every reference to a former member moves to a new placeholder account. Hours, approvals and comments keep adding up. The shared sign-in account goes only when no organisation refers to it, and the answer reads the same either way.

## [2026-12-23] privacy | A retention rule protects as soon as it is saved
It erases only after a preview and a switch. So an issued invoice can't be erased just because nobody has switched the rule on yet.

## [2026-12-23] privacy | Restriction is a database trigger
Handlers, imports and automations all write to the same tables. Only the privacy code sets `app.privacy`, which passes it.

## [2026-12-23] email | One way into the outbox
`mail::store` decides whether an address may be written to, and the worker asks again before sending. Never insert into `email_outbox` directly.

## [2026-12-23] secrets | Sealed with one server key
Two-factor and webhook secrets are sealed with `SECRET_KEY`, or `data_dir/secret.key` when that is not set. Losing the key means members set up 2FA again and webhooks need new secrets. A password reset also revokes API tokens: whoever took over the mailbox or the password may have made one.

## [2026-12-23] access | Visibility has one home
Closed workspaces leaked their folders and docs because three places each spelled out who may see a row. `crud::push_visible` is now the only one; lists, titles, search, trash and activity all call it.

## [2026-12-23] realtime | Event streams must say no-transform
The web proxy compressed the event stream and held events back. Engine tests can't see this; `apps/web/e2e/core.cjs` does.

## [2026-12-23] limits | The web server vouches for each visitor's address
Everything reaches the engine through the web app, so without this all visitors shared one sign-in limit. `instrumentation-node.ts` stamps the socket's address and the shared `PROXY_SECRET`; `TRUSTED_PROXIES` says how many hops in front are ours.
## [2026-12-23] paper | Pages come from Typst, people's text goes in as data
It shapes every script and writes tagged PDF without a browser. The template is the only source; its world denies files, so nothing typed into an agreement can run or read anything.

## [2026-12-23] paper | Our own small PDF reader
Overlay and sealing must keep the original bytes, and checking must refuse files that need guessing. General libraries rewrite files or repair silently. Checking uses the strict reader; uploads may be repaired.

## [2026-12-23] paper | Font files need a format 12 character map
The reader Typst uses returns no glyph for ids above 32767 in format 4, so a cut-down CJK font silently printed boxes for some names (﨑).

## [2026-12-23] paper | Signing is split into prepare and finish
A provider binds the person's approval to the hash, so the file must exist before they go to the browser and wait for them.

## [2026-12-23] agreements | The database decides who sees an agreement
Filters in handlers had to be right in a dozen places. Restrictive policies on the tables cover all of them, and a test walks every way out.

## [2026-12-23] agreements | A provider signs a file that already carries the answers
So the answers are printed inside a transaction that is rolled back, and recorded only when the person returns with an approval. Two people signing at once would each approve a file without the other, so the second one approves again.

## [2026-12-23] agreements | Room links never contain signing links
A room is shared by several people; a link in it would let any of them sign as one of them.

## [2026-12-23] access | "Restricted" on both sides is not enough
Values and files move between boards only when everyone who will see the target column could already see the source (`transfer::no_wider`). A mover could otherwise restrict the target to themselves. Automations move items through the same function.

## [2026-12-23] auth | Lockout is per address first
Eight wrong passwords stop one address for one account. The account-wide stop is 60, because anyone who knows an email can trip it.

## [2026-12-23] access | Reach is row security, not a filter in handlers
Restrictive policies read per-transaction settings that `Who::enter` alone sets. A handler that forgets about reach is still safe.

## [2026-12-23] portal | Clients are never given a row
Portal answers are built field by field with system rights after a seat check, and the team's preview is the same function. A new column therefore stays private until someone adds it there.

## [2026-12-23] reports | An emailed report is computed once per reader
Recipients differ in what they may see, so the figures are worked out as each of them. Someone who may not see the subject gets no mail at all.

## [2026-12-24] interface | Ids are written into the source, never derived
Deriving ids from labels would break automation with every wording or language change. `tools/ui-ids.mjs` writes one once; the static check finds missing and reused ids, the browser audit finds controls that need a row or value to be told apart.

## [2026-12-24] workflows | A workflow is an automation, not a second engine
Simple automations keep their trigger and flat list of actions untouched. A workflow is `kind:"workflow"` in the same table and shares triggers, actions, conditions, loop limits and the worker, so whatever one learns the other has.

## [2026-12-24] workflows | One transaction per step, one row per step
`automation_run_steps` is unique on run and path. The step's effect and its row commit together under a lease, so a crash either repeats a step that never happened or skips one that did. Mail and webhooks are written to their queues in that same transaction.

## [2026-12-24] workflows | Rights are read at every step
A run remembers who it acts as, never what that person could do. Someone who lost access while a run waited stops it at the next step.

## [2026-12-24] workflows | An action names a record as `record_id`
Steps have an `id` of their own, so the former setting `id` of update_record and remind_invoice was read as a record. Stored automations were renamed in 0017; the API still takes a record's id in `id`.

## [2026-12-24] alerts | An alert is worked out once per reader
Measures run as the reader. What someone may not see is left out silently, since even a refusal would tell them it exists. A chat channel gets what the alert's owner sees.

## [2026-12-24] notifications | Quiet hours hold back mail, never the inbox
Mail that people can't switch off (sign-in, legal documents, privacy, approvals sent to clients) goes round the waiting table altogether.
## [2026-12-24] duplicates | Certain takes a strong key, never a name
Two clients can have the same name and one client two spellings. A merge without a person therefore needs the same email, tax number, website, code or phone, and nothing that contradicts it.

## [2026-12-24] duplicates | References are found in the catalogue
A merge reads foreign keys and id columns from Postgres. Columns that must not move are listed with the reason in `refs.rs`, and a test fails when a new id column is in neither place.

## [2026-12-24] duplicates | The old id is a pointer, not a copy
`merged_into(id)` answers for a merged record, so links, API calls and imports by the old id reach the kept one. Undo clears the pointer and moves back only what still sits where the merge put it.

## [2026-12-24] import | A second id for a record only fills gaps
Two rows for one record would overwrite each other on every import. The later id is stored as an alias, and an alias never replaces a value.

## [2026-12-24] import | Files are copied last, over a connection that is never stored
Download addresses expire within the hour and the person confirms later, so only the attachment's id is staged. The connection waits in memory for two hours at most. A missing file is a warning, never a failed import, and the next run fetches only what isn't here.

## [2026-12-24] own-objects | Records of a user-defined type live on a board
A second record store would need its own views, forms, automations, imports and exports. A board already has them. Properties map to columns by key; new ones spread to every board of the type, and a column removed by hand is never brought back.

## [2026-12-24] projects | "Mine" is computed, not stored
Managing, being a member and being assigned on the board all count. SQL functions answer it as filter fields, so lists, reports and the API agree and nothing has to be kept in step.

## [2026-12-24] calendar-feed | One secret address per person
Calendar programs can't sign in. The token is stored as a hash, shown once, replaced on request and dead as soon as the person leaves.

## [2026-12-24] interface | White paper, black ink
The interface has no hue of its own: black is the action and the place you are, colour is for people's data and for alerts. Links carry a line instead of a colour. An organisation's own accent still replaces black.

## [2026-12-24] tokens | A backup token does one thing
Ordinary tokens still can't take everything at once. An owner can make one that downloads the full export and opens nothing else, so a scheduled backup doesn't hold a key to the data.

## [2026-12-24] data-model | A property and its columns are matched by key and only differences travel
Boards keep their own copy of each definition, so everything that reads columns works unchanged. A change is passed on as what differs, never as the whole definition, so a table keeps its widths, order and colours of its own.

## [2026-12-24] data-model | A preview is the real thing, rolled back
Imports and column changes run in full inside a transaction that is never committed, and the history rows they wrote are the answer. There is no second code path that could disagree about what will happen.

## [2026-12-24] lookups | Computed values enter SQL as one typed object
Formulas and lookups exist only in Rust. For questions they are worked out for the whole board with the reader's rights, put in a transaction setting and read once by the query, so grouping and filtering use the same SQL as stored columns and nothing stored can go stale.

## [2026-12-24] engine | Postgres doesn't compile our statements
The connections of the engine run with `jit` off. The counting statement behind the ontology has some 70 branches, and once a few tables were large its estimate crossed the threshold: Postgres spent 15 seconds compiling what ran in a third of a second.

## [2026-12-24] ontology | The designer writes the same steps an agent would
Every gesture in the designer is one step of `POST /model`, previewed first when values are already there. Where a card sits is kept in the browser: it is how one person likes to look at the model, and says nothing about it.
## [2026-12-24] reports | A figure and its records come from one statement
The records behind a report figure are read from the same rows the report adds up, not from a second query that is meant to agree. A test opens every figure of every report and adds the records up.

## [2026-12-24] dashboards | One description for people, agents and links
A dashboard is one piece of JSON. The gallery, the editor, the API, MCP and the CLI all read and write it, and the engine works out which filter reaches which widget, so all of them show the same figures. Viewing, changing and sharing are separate rights; the default stays "everyone in the organisation may change it", and the web app asks when a dashboard is made.
## [2026-12-24] time | A suggestion isn't stored
What could be logged is worked out from meetings, connected calendars, bookings and plans each time somebody looks, and becomes an entry only when they confirm it. The entry keeps its origin, unique per person, so two clicks or two agents can't log the same meeting twice. A stored "suggested" entry would have had to be kept in step with every calendar and left out of every sum.

## [2026-12-24] time | An answer covers what it was given for
Each conflict has a key made from the entries and minutes it is about. When those change the key changes, and an earlier "both were real" no longer counts.

## [2026-12-24] time | Holidays come from a data file
The holidays of 246 countries and their regions are computed ahead from an openly licensed library (`tools/make-holidays.py`) and shipped with the engine, so nobody's country is asked of an outside service. Each organisation gets its own editable copy, extended every year without bringing back what was removed.
## [2026-12-24] bundles | Rights are worked out from inside the organisation
A trigger that recalculated rights ran while an invitation was being accepted, before the transaction belonged to the organisation. Row security hid the bundles, so everyone's rights and limits were emptied. `refresh_access` now sets the organisation itself. A trigger that reads other tables must never rely on its caller's scope.

## [2026-12-24] projects | Own statuses count as a built-in one
`project_statuses` holds an organisation's own names and colours; each counts as planned, active, on hold, completed or cancelled. `projects.status` stays the built-in one and is kept in step in the database, so reports, alerts and capacity need no change. Managers add and change custom fields; removing one stays with admins.

## [2026-12-24] outside-people | Part of a board, enforced in the database
A guest's seat has a scope. `assigned` works out the visible items once per transaction (`enter_outside`) and restrictive policies on items, comments, files and events do the rest, so no endpoint can forget it. Tagging a guest on an item shows it to them. Asking for access always answers the same, so it can't reveal what exists.

## [2026-12-24] tabs | Side pages are the real pages
A page beside another is the same component with its own address, not a frame or a special preview. `usePlace()` gives a page its own address and keys; reading `location` or listening on `window` without it breaks as soon as two pages are open. Breakpoints follow the width of the pane. Every new page is listed in `components/shell/routes.tsx`, and a test compares that list with the files.

## [2026-12-25] graph | Edges are read, never stored
The graph has no table of its own: every edge is worked out on request from the column, link, cell, attachment or text that holds the connection, and names it. So it can't go stale and can't say more than the record does. A far end is checked against the reader's rights before anything is counted, and long lists are counted inside the same query that hides rows, so "12 more" never includes a hidden one. A file in a restricted column is now as hidden in the graph as its cell. Paths avoid people first, because two records sharing a manager is seldom the answer.

## [2026-12-25] context | The catalogue describes itself
Tables, links, metrics, lineage and use are read from the data model on every request with the reader's rights, so there is nothing to keep up to date. People add only what can't be known: meanings, rules, words, example questions. Meanings of built-in tables and fields are in `crates/server/src/context/words.txt`, and a test fails when a new field has none. Text from a file or an agent is marked and unconfirmed until someone certifies it; a certificate belongs to the exact text. Imports show first, never overwrite silently and never carry certificates. A figure's evidence is worked out again from the same question, not stored.
## [2026-12-25] designs | What was sent stays as it was sent
A design is data: settings, two rich texts and the words of the mail. One description of the page (`Bill`) feeds the PDF, the Word file and the web page, so they can't drift apart. Issuing a document copies its design onto it; editing or deleting the design later never changes what a client received. The editor's preview is the real PDF from the server, not an imitation in HTML.
## [2026-12-25] boards | A database is a folder of tables
Tables that belong together were already folders of boards with an object type, so the tabs under a table and the Schema canvas read that. There is no second store, no second set of rights, and moving a table in the sidebar moves it between databases. How a column is totalled stays with the board: two tables of one type may want different answers.
## [2026-12-25] reports | Own project statuses are names, not new maths
Grouping by project status shows an organisation's own statuses with their colours. A filter on a built-in status still finds everything that counts as it, so existing reports and dashboards keep their figures.
## [2026-12-24] booking | A public page works with its owner's rights
A booking link reads what is taken as the system, so it is right even for an owner who can't see everything, and hands out starting times only. It writes the meeting and the contact as the owner, so it ends when they leave or lose access. The time stands on the meeting alone: moved or deleted anywhere, the visitor is told. Bookings for one owner wait for each other, so a time can't be given away twice.
## [2026-12-25] api | One layer translates, handlers keep speaking JSON
Formats, lenient reading, `Idempotency-Key`, `ETag` and the pace of a token sit in `wire/`, around the router, so a new route has all of it. A value with two meanings (01/02/2026, 1.234, two people of one name) is refused with what to send instead; nothing is guessed. A name written exactly the same wins over one that differs in capitals. That is also the lookup an index can answer: row security keeps Postgres from using an index on `lower(…)`.
## [2026-12-25] bulk | A load is quiet, and holds a lock instead of a timer
Rows of a large file write their events, but automations, webhooks and live pages hear of the load once, at its end. Ids count up from the job's own start, so undoing and resuming find them without a list. Whoever works on a job holds an advisory lock on its own connection; when a server dies the lock goes with it and the next one carries on after the last saved rows. Duplicates aren't blocked during a load, they are found afterwards.
## [2026-12-25] api | openapi.json learns from the tests
The contract in `docs/API.md` says which calls exist, and a test fails when a route is missing there. What they take and answer is recorded from the calls the tests make (`KEYSTEAD_RECORD`) and folded into `platform/shapes.json` by `tools/openapi-shapes.mjs`. Run both after changing what an endpoint answers.

## [2026-12-25] charts | One look, checked in one place
How a chart or table is drawn is one description, `settings.look`, listed once in `insight/look.rs`. The same list checks it, explains it to agents and refuses what it doesn't know. Whatever changes a figure (order, the largest ones, `Other`, hidden columns) happens in the engine; colours, labels and axes in the browser, so picking a colour loads nothing. Places in a palette come from the unfiltered question: a client keeps its colour when a filter takes the others away.
## [2026-12-25] charts | Suggestions and findings are rules, not a model
Suggestions count what the answer holds: kinds of fields, distinct values, gaps, signs, shares. Each has its reason, unsuitable kinds say why and can still be used. Findings use the median, the usual distance from it and a rank test for direction, need at least ten records, carry their numbers and lead to the records. They say that something is so, never why.

## [2026-12-25] time | My week proposes, the person decides
My week joins what already exists: the calendar, the suggestions, the checks and the timesheet. It writes nothing. A suggestion becomes an entry only when its person logs it, one by one or all at once, and always their own.
## [2026-12-25] invoices | What is shown as ready is worked out by what writes the invoice
Ready to invoice and the draft use the same lines and rates, so they come to the same amount. Only approved time counts. A fixed price is invoiced by its completed phases, capped by the agreed price less everything invoiced on the project, drafts included. Quote and project share locks, so one price can't go out twice by two roads.
## [2026-12-25] invoices | A promise is a date on the invoice, a note is a comment
Finance writes the promised day on the document and what was said as a comment, so both show wherever the invoice does, and automations can wait for the day. Neither is in the client's copy. The page prepares a reminder and never sends one.
## [2026-12-25] leave | Balances are worked out, never stored
Allowance, taken, booked and left come from the rules, the working hours and the approved time off each time, so changing any of them is right at once. Rules start with a year, so past years keep theirs. Two requests of one person wait for each other before they are checked.
## [2026-12-25] projects | What is expected comes from bookings, not from a guess
Cost and revenue at completion add the work that is booked or planned to what happened, at the rates logged time would get: both use the SQL function `work_rates`. Each booking, entry and order is one row of `project_ahead`, so every figure opens to the records it is made of. Tentative bookings are shown apart and never added.
## [2026-12-25] bulk | A job has its person's rights, not its token's
A job is written with the rights its maker has when it runs, asked anew at its start. Tokens only know read and write today, and a job can only be made by one that may write, so nothing is widened. Once agents get limits of their own, a job must keep the limits of whoever started it and apply them to every row, or a file becomes the way round them. What a program may never do is therefore refused for every file already: certifying a figure.
## [2026-12-25] api | "Not there" and "not yours" read the same
A record someone may not open is answered like one that doesn't exist, by id and by outside id, before anything about it is compared. Its outside id can't be used for another record either, or a load would quietly take it over. So an upsert under such an id is refused where an unused one makes a record: that an outside id is taken can be learned, as with any unique name, but nothing of what it stands for.
## [2026-12-25] invoices | A maximum is checked when an invoice is made and again when it goes out
Used, left and what fits come from the lines the invoice would have, not from a second sum. Making a draft counts drafts, so two people don't take the same room; sending counts issued invoices, so a forgotten draft blocks nobody. Both hold the project's row. Past the maximum the default is to leave work open or take it off, going over is always somebody's decision and stays on the document as `allow_over`. Invoices for several projects note the project on each line. Warnings carry percentages, no amounts.
## [2026-12-25] invoices | Parts of a price and client orders are counted from the invoices
A line remembers its part of the billing plan and an invoice its order; nothing keeps a running balance that could drift. With a plan, phases are no longer invoiced by themselves. A bill that names no part fills the plan from its first part, because that is where deposits stand. Whoever sends an invoice holds the project's and the order's row. An order is picked for an invoice only when it covers all of its projects; going over one is allowed per invoice, never silently. The sums ignore that a person may see only some clients, or they would think there is room.
## [2026-12-25] documents | Approval is checked where a document is written, not where it is sent
Every way out of draft ends in the same after-write hook, so the rules sit there and see the document as stored, with changes that came in the same request. Reasons are looked up again each time and compared with who has agreed, so a rule made later also counts and an approval is never carried to other content. Several rules ask side by side, their steps one after the other. An author is never asked; without a rule a sole manager can still sign off their own work. Managers can switch rules off, and that shows in the history.
## [2026-12-25] agents | An agent is narrower than its person, never beside them
Each call reads the person's rights again and then the agent's limits, in one gate in front of every route, and row security does the rest. A call that isn't listed in `CALLS` (`core/agents.rs`) is refused, and a test fails while a route or a tool isn't listed. So a new endpoint is closed to agents until somebody says which right it belongs to.
## [2026-12-25] agents | What acts later keeps the limits of who set it up
`agent_marks` remembers which agent set up a schedule, a link, a webhook or a load. Whatever works later asks `agents::later::behind` who it acts for, so pausing an agent stops all of it, and a load looks again before every batch. When a person saves such a thing themselves it becomes theirs; a new name or switching it off isn't that.
## [2026-12-25] agents | A yes is for what was shown
A request keeps what would happen, in words. It is worked out again when somebody says yes, and if it differs they are asked again. It runs once. A yes needs a signed-in person, never a key, and wider limits can only be given by the person the agent works for.
## [2026-12-25] identifiers | A control knows what it does
`tools/ui-calls.mjs` follows each control through the code to the calls it makes, what it opens and where it leads, and the map says so with the tool that does the same. What can't be followed needs a line in `tools/ui-reasons.json`, or the check fails. Every call the screens make has to be in the contract.
## [2026-12-25] agents | What names somebody else's client is out of sight too
Recurring rules, saved reports, alerts, automations, metrics and widgets belong to no project, so an agent held to one client could read another's name in them. `names_outside` hides from such an agent whatever names a client, project, board, deal or contact outside its limits. It looks with the person's rights, or it couldn't tell. Words alone, such as a client's name typed into a title, can't be recognised.
## [2026-12-25] access | Deleting and reports apart from editing
`useCan(area, 'delete')` hides delete where the level is only edit, and reports open for `analytics` alone. The menu shows Reports to whoever may see the totals of any area.
## [2026-12-25] agents | A schedule asks for its right every time
Mail set up by an agent stands still when the agent is off, and also when it or its person lost the right it was set up with, or has to ask for it now. `agents::later::still` puts the first call before the present limits again, so a schedule can't outlive a right that was taken away. A public link an agent made is closed while the agent is off.
## [2026-12-25] agents | Old versions show both sides of a change
An agent held to some clients sees a version only when neither it nor the one before names anything outside its limits, because the words of a change quote both.
## [2026-12-26] query | A link is read with the reader's rights, and never doubles a row
A field behind a link (`project_id.company_id.owner_id`) is joined by the id of the record there, from a subselect with the same row rules as if that table were asked by itself. What someone may not see is empty in every way: shown, grouped, filtered, sorted, added up. A table without right to it isn't offered and answers like a field that doesn't exist. Three links at most.
## [2026-12-26] query | One figure stays `measure`
`measures` came later. A question with one figure and no name of its own is kept as `measure`, so everything saved before reads and answers as it did, and only new questions carry the new part.
## [2026-12-26] reports | The arrangement behind a figure belongs to the report
Columns, order, sort and column filters of the records behind a figure are part of the settings of the report or widget (`records`), so versions, copies and undo have them without more work. They hold as long as the table stays the same. A new report starts with the person's last one for that table (`record_views`), else the organisation's. A field the reader may not see is left out of the answer, not of what is kept.
## [2026-12-26] dashboards | Filters follow links only when told to
A filter made before links existed goes by the field of the table itself, and a widget without one was never filtered. Following links by itself would have changed those figures, so a filter does it only with `links: true`, which new ones get.
## [2026-12-26] assistant | An agent like the others, which asks where others are refused
Each person's assistant is an agent with the look-only limits until they change them. A call beyond its limits, but within its person's rights and in an area it may look at, becomes a request to the person (`Rules::lifted`) instead of a refusal, and is made once after a yes. Sending, sharing, deleting, money, approving, bulk changes and automations always need that yes, also if its person allowed them (`Rules::careful`), because what it reads can hold planted instructions. Settings, access, privacy and `/assistant` itself stay closed to it.
## [2026-12-26] assistant | Figures are checked, not trusted
The model may write any number. `assistant/evidence.rs` looks each one up in the results of the question and lists those that aren't there, and so for sources and linked records. Results are not stored: a source keeps the tool and its arguments and is asked again with the rights of the reader when it is opened.
## [2026-12-26] assistant | What goes to a provider, and what never does
Nothing goes out before an admin saved a key, tested it and switched the assistant on. A provider's own error text is dropped, since it can repeat part of a key. No switch to another model when one declines: the admin chose the model and its price. Private model servers only where the operator lists them in `AI_PRIVATE_HOSTS`.

## [2026-12-26] documents | The hours grid writes ordinary lines
A quote's grid lives on the document; saving turns it into lines with a key of their own, so totals, taxes, designs, approvals and invoices need not know it. Prices are looked up live on a draft and kept as saved afterwards. Its totals add up the rounded lines, so they always match the paper. Rate cards got first and last days in the one function that prices an hour, so logged time, forecasts and grids agree.

## [2026-12-26] documents | Limits don't depend on who looks
Approval rules, agreed maximums, billing plans and clients' orders are checked against everything the organisation has, also where the sender is limited to some clients or is an agent with a smaller scope. `document_rules` (0035) and `aside`/`back` in `business/util.rs` set those limits aside for the check alone. What the answer says names a project or an order only if the caller may see it. Before, a row out of sight was a check left out. Row policies can therefore stay strict: approval rules of other clients are not listed, reported or found.

The organisation's full export leaves out conversations with the assistant and the connections to model providers.

## [2026-12-27] time | 75 % was never anybody's target
`people_profiles.billable_target` had 75 as its default, so nobody can tell an entered 75 from an untouched one. 0038 takes a 75 that was never changed as no personal target and any other number as one for all time. The column stays and shows the target that counts today. No target is not 0 %: hours on days without one count neither for nor against it.
## [2026-12-27] time | Targets look at the role somebody had then
`job_role_history` starts from what the event log still knows. Where it doesn't, the answer says so (`role_known`) instead of using today's role silently.
## [2026-12-27] planner | A booking keeps what was meant
Half of each day, or 40 hours in all, is stored as that, and `booking_days` works out each day when asked. Anything that adds up booked hours has to go through that function; `hours_per_day` is an average and only right for the simplest kind.
## [2026-12-27] calendar | A series is ordinary meetings
Repeated meetings are rows of their own with a shared `series_id`, not a rule that is unfolded when read. So each can be moved, logged, cancelled and found like any other, and rooms are taken for each date. The price is an end: two years or 200 meetings.
## [2026-12-27] calendar | Rooms are kept by the database
A trigger copies the times of a meeting into `resource_uses` whichever way it changes, and an exclusion constraint makes an overlap impossible. The friendly message before it is only that. Cascades, restores and merges are covered by the same trigger.
## [2026-12-27] calendar | Private means private from owners too
A restrictive policy hides private meetings from everybody not in them. `private_meetings` gives their times, and nothing else, to the calendar and the search for a free time.
## [2026-12-27] reports | Rows from the same facts as the records behind them
Hours free ahead, planned against actual and time off sum the facts that a figure opens to (`reports/ahead.rs`), so there is no second query that could disagree.
## [2026-12-27] time | A sheet is never empty when there is something to offer
Without assigned tasks, bookings or a project of one's own, the timesheet offers what somebody worked on in the last four weeks (`why: recent`), as long as it is open and they may see it. Whether somebody was given work is asked of all of it, also of rows with hours, so logging on the first row doesn't take the others away. With nothing at all, the one thing to do is a button in the middle.
## [2026-12-27] time | The week goes by the day of whoever looks
Every screen asks for its week by date. When it is another day at the organisation, around midnight or in another part of the world, the sheet says so.
## [2026-12-27] reports | Billable work on a day off is above target
A row without available hours showed nothing while the total and the records counted those hours. Now all three say the same.
## [2026-12-27] reports | Formulas are one language with two ways to work them out
Boards evaluate the tree, reports turn it into SQL. `boards_and_reports_give_the_same_answers` runs the same 160 formulas both ways; what differs on purpose (a missing date, a division by zero) stands there. Texts of a formula are bound as one array and read by number, so the SQL holds no piece of what was typed. Whole numbers are cast to numeric first: integer division gave 0 for every share.

## [2026-12-27] reports | A formula out of sight doesn't exist
When a reader may not see one of its fields, the formula is left out before the question is read, so every message is the one for an unknown field. That keeps totals, filters, order and errors from telling anything, without a check in each of them.

## [2026-12-27] reports | A formula is told only to who may know it
Two places told more than the figure: a widget's drill-down question (`ask`) carried all of its own formulas, and a public dashboard link carried the widget's settings with them. `ask` now holds only formulas it uses, a public link none. A circle names another formula only if the reader may see it. One bad record gives an empty value, never a failed report, and all formula SQL of one question together has a limit.

## [2026-12-27] context | Another system is described, never connected
`context_systems`, `context_tables` and `context_links` (0039) hold what a company keeps elsewhere. They join the same catalogue as boards and formulas, so rights, search, notes, certificates, history and exports needed no second way. There is no row, no connection and no secret, and every answer for an assistant says so, because a described table looks as if it could be asked. Restricted systems are left out while loading, before anything is worked out from them.

## [2026-12-27] context | Unknown tables of a file are made before the rest is planned
An import first makes outside systems, tables and links inside a savepoint, then plans everything else against that catalogue, also for the preview. Rules and words about an outside table therefore find it. When some are left out the savepoint is rolled back and made again without them.
## [2026-12-26] dashboards | A linked report is looked up for whoever reads
A widget that shows a saved report keeps only the report's id. Its kind, question and name are read each time under the reader's own rights, so a shared dashboard can't pass on a private report, and a deleted and a closed one sound the same. The report's own period and people stay behind: on a dashboard its filters decide. Public links read under whoever made the link.

## [2026-12-26] dashboards | A lock is about the dashboard, not about rights
The engine puts the stored value of a locked filter in place of whatever is sent, for editors too, so a figure, its file, its mail and its records always agree. Readers can still ask the same question elsewhere if their rights allow it. Whoever must not see something needs less access, not a lock.

## [2026-12-26] dashboards | Folders never open anything
Access to a folder comes from its topmost folder and decides who finds and arranges it. What lies in it keeps its own access and is neither listed nor counted for those who may not open it. Deleting a folder never deletes content.

## [2026-12-27] dashboards | Shared pages show changes once their maker confirms
A public link and a mail to people outside work with the rights of whoever set them up, so that person answers for what they show. `insight/stand.rs` keeps which version of the page, and of each report on it, they stand by; making the link, changing the page oneself and confirming all count. `report_authors` holds who changed a page apart from its versions, because those are thinned out. Any new way to show a page to people outside goes through `stand` too.

## [2026-12-27] reports | Whoever shares a page stands by its formulas too
A kept formula changes figures without touching the page, so links and mails to people outside look at `formula_authors` the way they look at `report_authors`. Formulas are found through the widget, the report it follows, its metric, the page's filters, other formulas and links between tables, and with the engine's own eyes, because a maker who can't open a formula still has to hear that others changed it. Versions of formulas stand beside those of pages in `stood` and `held`, under the formula's id.

## [2026-12-28] banking | A proposal is only booked as it was shown
Two lines can claim one invoice, and one booked in between changes what the other would do. Every proposal has a `key` over the line, its parts and what is open on them. Confirming with a key that no longer fits is a 409, and the bulk confirm leaves such a line alone and says why.

## [2026-12-28] banking | The same line, and one that only looks the same
A line is known by a fingerprint of day, amount and words, counted within a day so that two equal ones both stay. Files of one bank word a line differently by format, so a line of the same day and amount with other words is `alike`: left out unless somebody ticks it.

## [2026-12-28] banking | Bank details never travel
They are sealed in a column called `secret`, which every export leaves out. The hash that finds changes is keyed, since account numbers are few enough to try them all. Statements keep only a masked number of the other side.
## [2026-12-28] safety | Access ends in one place
`platform/leave.rs::cut` ends everything that lets somebody in or acts in their name, whether they were removed in the dialog, by an older call, or by the company's directory. What it knows is one table, `KINDS`: a new thing that works in a person's name gets a line there. Links whose address the leaver knows are only handed on when somebody says so. Access ends and is saved before open work moves, so a failure there never brings it back.

## [2026-12-28] safety | A stop is a layer of its own
`org_stops` says what is off; nothing that is paused one by one is touched, so it stays as it was afterwards. `Who::enter` reads it with every change of identity, which is why it counts at once on every server. A project is hidden by restrictive row policies called `stopped…`; a new table with `project_id` or `board_id` needs one (`tests/stops.rs` says so). Workers leave out what is held when they claim it: something that is claimed and then hidden from the worker comes up for ever.

## [2026-12-28] safety | Who was erased is known outside the database
The erasure and its line in `erasures` are one transaction; the line is appended to `ERASED_LIST` right after and then emptied in the database. An erasure whose id is in the restored database was made before that backup, so it isn't repeated: somebody who came back later keeps their new record. `deploy/restore.sh` refuses to call itself done when the list can't be gone through.

## [2026-12-28] deploy | The scripts write down what they did
`server_runs` holds backups, practice restores, updates and looks for updates. The app shows only that. `deploy/update.sh` is one function, because it replaces itself while it runs, and starts the engine before the pages so that nobody writes into a version that may be taken back.
## [2026-12-28] work | A task needs a name and nothing else
`POST /tasks` finds the board, the people column and the date column by itself, for people, agents and scripts alike; it falls back on the place the person used last and asks when there is none, never guesses. The New menu opens with what people make every day, typed text becomes a task with Enter, and lists of own work finish a task in one click with undo. `e2e/clicks.cjs` does the daily jobs of each role and fails when one takes more clicks than it says. Dropdowns without a search box answer to arrows and typing.

## [2026-12-28] security | Attacked from inside, and in the same moment
`attack_inside` asks every route as each role, as somebody limited to one client and with keys that only look; `attack_moment` sends the same request many times at once. The screens now give payments, sending and converting an `Idempotency-Key` that stays the same until an answer came (`once` in `lib/api.ts`), since a lost answer and a second click would have booked a payment twice.

## [2026-12-28] security | Odd input, files, links, page rules
`attack_input` sends 10,000 odd values to every route and tries disguised files, huge archives, guessed links and text that carries code. A route that panics now answers 500 (`CatchPanicLayer`) instead of dropping the connection. Every statement ends after two minutes (`LONGEST` in `lib.rs`); updates run on a connection of their own without that limit. Pages get a nonce per view from `src/proxy.ts`, so the root layout is dynamic; `page-rules.cjs` opens every page and plants a script. A script tag of our own needs the nonce from the `x-nonce` header. Locks that only keep others from writing use `for no key update`: `for update` on `orgs` or `users` waits for everybody who refers to them.

## [2026-12-28] work | Cover keeps what was there before and what it left behind
One plan (`cover_plans`, `cover_pieces`) serves an absence and somebody who leaves; the older one-colleague hand-over stays. Every piece stores `before` and `after`: on the way back only what still equals `after` is touched, so a colleague's own changes and later reassignments win. A booking is never edited in place: `lay` cuts it anew from `before` for the current days, which makes extending, shortening and undoing the same step. Shares are kept as fractions of the hours needed (`cover_hours`, as if nobody were away). Bookings, meetings, new dates and who approves move when the plan is applied, because they carry dates; tasks and repeating rules move on the first day (`cover::run_due`). Changing or refusing time off takes its cover along through the hook on `time_off`. Prices are worked out in the preview only and never stored.

## [2026-12-28] onboarding | The plan is a document, the way of a person is rows
`onboarding_plans.draft` and `onboarding_versions.content` hold whole plans, so undo, compare and restore are cheap. Starting somebody copies the published steps into `onboarding_steps`; publishing changes nothing for people under way until somebody chooses to bring them along, after a look at what would change for each. Finished steps are never touched by that.

## [2026-12-28] onboarding | A plan never opens a door
Linking a private page into a step doesn't share it. The editor is told who can't open it and may offer it properly, with the rights of whoever does so; the newcomer sees that the page exists only as "ask your buddy". Buddies and helpers see the steps that concern them and the progress. Answers to a quiz or a survey are for the person, their manager and whoever runs onboarding, and every average needs three people.

## [2026-12-28] onboarding | Whoever is expected but not there yet
A journey may wait for an email address. It begins when that person accepts their invitation, with the dates of the day they really start. Somebody whose access ends has their journeys ended with it; a buddy or manager who is away or gone is named on the journey instead of leaving steps with nobody.

## [2026-12-28] website | Explains itself, and belongs to whoever runs it
Texts, steps, roles and questions live in a Payload global; the same words in `lib/website.ts` are its defaults and what shows when the content database is away. A changed default is a changed column, so it needs a Payload migration. `/` stays the way in for people who work there unless the owner puts the website in front.

## [2026-12-28] automation | A reserved run waits for its lock
Two workers looking for work at once could leave a workflow lying for the two minutes of its lease: one had reserved it, the other still held its row for a moment, and the first skipped what it had just reserved. Claiming may skip locked rows; whoever has claimed must wait. Found because GitHub's run of `nothing_happens_twice` failed once.

## [2026-12-28] tooling | One place says which Rust
GitHub's jobs read the Rust version from `deploy/server.Dockerfile`. Written down in several places, a proposal for a newer one was tested with the old.

## [2026-12-29] banking | Payments are looked at before they are approved
A payment run waits on Home and in the inbox of everyone who may approve it, but with Review instead of Approve: accounts and warnings are only on the run itself. `GET /payment-runs?for_me=true` applies the rule of the approval, so the lists never offer what would be refused.

## [2026-12-29] agreements | The project after signing is chosen like one started by hand
Billing, maximum, template, tasks and bookings are on the agreement. A start that fails is told to the owner once; before, it was retried in silence.

## [2026-12-29] docs | Several people write in one page
No second store and no library for it. A save still names the version it was made on; whoever comes second joins their text with the first in the browser (`lib/merge.ts`: blocks, then letters) and saves again. So programs and agents that write through the API join in too, and the text in the database is always the whole text. What somebody wrote wins over somebody else's removal of the block around it. Cursors travel over the event stream and are kept nowhere. Since pages are now saved every half second while others are there, events about docs no longer carry the text.

## [2026-12-29] mailbox | Mail is read at the provider, not copied
People connect their own Gmail or Outlook. A copy of everybody's mail here would be the most sensitive thing in the product, so there is none: the client's page asks the provider when somebody looks. What a colleague should see, its owner adds to the history, where it is an activity like any other; a hash of the mail's own id keeps two people from adding the same one. Only a signed-in person reaches a mailbox, never a token or an agent, because mail is where strangers write what they like. Written from Google's discovery documents and Microsoft's published docs, tried against a stand-in only.

## [2026-12-29] docs | Canvases and item descriptions join too
A canvas is joined shape by shape: every shape has an id and a version, so both people's changes stay, and on one shape both sides work out the same winner. A description used to be saved over whatever was there, and words could vanish without a sign. Now a save from the screen names the text it started from (`was`), gets a 409 when that has moved on, and joins like a page. Programs that don't send `was` write as before.

## [2026-12-29] money | Electronic invoices, both ways
Written as Peppol BIS Billing 3.0 (UBL), because it is the one form of EN 16931 taken in the most countries; read from UBL, CII and PDFs with an invoice inside. `tools/einvoice-check.sh` holds our samples against the official rules; they aren't copied here. The reason for "no tax" is always a person's word: we suggest, never decide. What is owed on a supplier's bill is their total, so a cent of rounding becomes a line. The file never carries payments, so it is the same file whenever it is made. Sending over the Peppol network needs an accredited provider and stays outside. A bill's number is now unique per supplier; before, two suppliers with "1001" collided.

## [2026-12-29] money | A code to scan and pay
The European transfer code (EPC069-12) before card payments: no provider, no fee, no money through us. The account is the default bank account in that currency. If the typed payment details name another one, there is no code, because paper and code must never disagree. `pay_into()` lets people and agents who can't see the bank still send an invoice with it; it gives away only the account printed on invoices.

## [2026-12-29] money | Commission is worked out, statements are kept
Open commission is never stored: it follows from invoices, payments and rules, so nothing can drift. A statement stores its lines, and each sale is settled once per role even when its owner or the rule changes. What happens to a settled invoice later is the difference between now and what was settled, on the next statement. People see only their own; nobody but the owner settles their own.

## [2026-12-29] mail | Email series leave from a person's own mailbox
Only there can an answer be noticed, and mail between two people arrives better than bulk mail. A person starts a series; agents may only write one. `sending` is set in its own transaction before a mail leaves, so a crash never leads to a second one: the series stops and its owner says whether it left. The opt-out link names the run, not the series, whose name is for colleagues.

## [2026-12-29] crm | A score is stored on the record, its reasons too
Stored, so lists, reports, alerts and agents have it like any number. Worked out by the server for everybody alike, not per reader. Working it out isn't an edit: `updated_at` stays, no events go out. A closed deal keeps the score it closed with, so people can later see whether scores told the truth.

## [2026-12-29] files | Recordings are ordinary files
A voice note or screen recording is made in the browser and uploaded like any attachment, so access, export, erasure and limits need nothing new. Pages of our own site may ask for the microphone and the screen; pages shown inside others may not. Safari writes m4a, others weba (sound only, so the type is not taken for video).

## [2027-01-01] dashboards | A changed metric waits like a changed formula
Somebody with fewer rights could change a named metric, and a link or mail made by somebody with more showed the new figure outside. Metrics now have authors and versions in `formula_authors`, written by a trigger, so imports and undo count too. Metrics from before have none until their next change, so nothing that is shared today starts to wait.

## [2027-01-01] platform | What the OWASP list for applications brought out
Went through levels 1 and 2 of ASVS 5.0 ([ASVS.md](../docs/ASVS.md)). A new password can't be mostly the person's own name, address or company. Over https cookies are called `__Host-` or `__Secure-`, so an address beside ours can't plant one; updating signs everybody out once. Setting up the second step needs a sign-in of the last ten minutes or the password, and ends the person's other password sessions. Somebody signed in who is refused for want of rights is logged, once in ten minutes per person and address. Long parts of the path are left out, as they can be secret links.

## [2027-01-01] platform | Uploads are checked for viruses
ClamAV beside the engine, over its own protocol (`scan.rs`), behind an optional part of the installation. Checked before keeping, in the writer all uploads share; the few that arrive as bytes call `scan::look` themselves. A silent scanner refuses uploads: a check that is skipped when inconvenient protects nobody. Not a job afterwards, as others could open the file meanwhile. What the server makes itself isn't checked. `scan-files` lists what is found in older files and deletes nothing, as scanners are wrong at times.

## [2027-01-02] tests | The suite passes on other dates too
Tests that take today for a working day or the middle of a year fail on some mornings. The whole suite ran with the clock of the tests and of Postgres moved (libfaketime) to a Saturday, a Sunday at a month's end, a quarter's end and New Year's Eve. `no_question_holds_the_database_for_ever` can't pass that way: with a moved clock Postgres doesn't keep its own time limits. It brought up one fault in the app: a week's hours in the cost calculator were an average over 365 days, which has a weekday or a weekend day too many.
