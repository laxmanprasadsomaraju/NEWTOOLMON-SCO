# HTTP API contract — base `/api/v1`

Auth: `Authorization: Bearer ks_pat_…`, or the `ks_session` cookie (cookie writes also need header `x-keystead: 1`).
Errors: `{"error":{"code","message","field"}}`. Dates `YYYY-MM-DD`, timestamps RFC 3339, money as JSON numbers. Lists: `{data,total}`.
Filter AST: `{"and":[{"field","op","value"},{"or":[…]}]}`; ops `eq ne gt gte lt lte contains not_contains starts_with in not_in empty not_empty between within`.

## Generic resources
`GET /schema` → `{resources:[{key,singular,label,module,icon,title,fields:[{name,type,of?,required,readonly}],can_write}],modules}`
`GET|POST /r/{resource}` · `GET|PATCH|DELETE /r/{resource}/{id}` · `POST /r/{resource}/{id}/restore` · `POST /r/{resource}/bulk {create,update,delete}`
Query: `filter`(JSON) `q` `sort`(`-field,field`) `limit`(≤1000) `offset` `trashed` `fields`(comma list; returns only those plus `id` and `_labels`). Rows carry `_labels:{company_id:"Acme"}` for refs and `custom:{}`.
Resources: teams job_roles people_profiles holidays workspaces folders tags sprints goals key_results docs dashboards widgets templates recurring_rules favorites companies contacts pipelines deal_stages deals activities projects project_phases project_members risks bookings time_off work_types time_entries timesheets documents document_lines payments expenses products taxes ledger_accounts exchange_rates rate_cards rates retainers retainer_periods budget_targets object_types link_types links metrics custom_fields

## Auth & organisation (module `platform`)
`POST /auth/register {name,email,password,org_name,currency?,timezone?}` · `POST /auth/login {email,password,code?}` (422 field `code` = 2FA needed) · `POST /auth/logout` · `GET /auth/me` → `{user,org,role,grants,orgs,modules}` · `PATCH /auth/me {name,title,phone,timezone,color,avatar_url,settings}`
`POST /auth/password {current,next}` · `POST /auth/forgot {email}` (always 204) · `POST /auth/reset {token,password}` · `POST /auth/switch-org {org_id}`
`POST /auth/2fa/setup` → `{secret,otpauth_url}` · `POST /auth/2fa/enable {code}` · `POST /auth/2fa/disable {password}`
`GET /auth/sessions` · `DELETE /auth/sessions/{id}` · `GET|POST /auth/tokens {name,scope:read|write,expires_in_days?}` → `{id,token}` once · `DELETE /auth/tokens/{id}`
`GET /auth/invite/{token}` → `{email,org_name}` · `POST /auth/invite/{token} {name,password}` accepts
`GET|PATCH /org` · `GET /org/members` → `[{user_id,name,email,color,avatar_url,title,role,grants,active,team_ids}]` · `PATCH|DELETE /org/members/{user_id} {role,grants,active}` · `GET|POST /org/invites {email,role}` → `{id,url}` · `DELETE /org/invites/{id}` · `PUT /teams/{id}/members {user_ids,lead_ids}`
`GET /org/audit?object_type&actor_id&before&limit` · `GET /org/export` → full JSON bundle (owner)

## Boards (module `boards`)
`GET /boards?workspace_id&archived` · `POST /boards {name,workspace_id,folder_id?,template?:key|id,visibility?,item_name?,object_type_id?}` · `GET /boards/{id}` → `{board,access,groups,columns,views,members}` · `PATCH|DELETE /boards/{id}` · `POST /boards/{id}/duplicate {with_items}` · `POST /boards/{id}/archive|unarchive|restore` · `PUT /boards/{id}/members [{user_id,access}]` · `POST /boards/{id}/save-as-template {name}` · `GET /board-templates`
`POST /boards/{id}/groups` · `PATCH|DELETE /groups/{id}` · `POST /groups/{id}/duplicate`
`GET /column-types` → `[{type,label,category,icon,default_settings,readonly}]` · `POST /boards/{id}/columns {name,type,settings,scope?,after?}` · `PATCH|DELETE /columns/{id}` (`type` change converts values) · `POST /columns/{id}/duplicate`
`POST /boards/{id}/views` · `PATCH|DELETE /views/{id}`
`POST /boards/{id}/items/query {filter?,sort?:[{field,desc}],group_id?,parent_id?,q?,limit?,offset?,include_subitems?,archived?}` → `{data:[Item],total}`. Filter fields: column keys, `name`, `group_id`, `created_at`, `updated_at`, `created_by`, `parent_id`.
Item: `{id,board_id,group_id,parent_id,name,key:"T-12",seq,cells:{key:value},computed:{key:value},position,version,update_count,file_count,subitem_count,created_at,created_by,updated_at}`
`POST /boards/{id}/items {name,group_id?,parent_id?,cells?,position?}` · `GET|PATCH|DELETE /items/{id} {name?,group_id?,parent_id?,cells?(merge; null clears),position?,description?,version?(409 on mismatch)}` · `POST /items/{id}/duplicate|archive|restore` · `POST /items/{id}/move {board_id,group_id,map?}` · `POST /items/batch {ids,action:update|delete|archive|move|duplicate,patch?}`
`POST /items/{id}/timer/start|stop` · `GET /items/{id}/links` · `PUT /items/{id}/description {content}`
`GET /boards/{id}/summary?group_by=group_id&filter=` → footer aggregates per column · `POST /boards/{id}/reorder {items:[{id,group_id,position}]}`
`GET /boards/{id}/schedule` → `{items:[{id,name,start,end,slack,critical}],edges:[{from,to,type:FS|SS|FF|SF,lag}]}` · `POST /boards/{id}/baselines {name}` · `GET /boards/{id}/baselines`
`POST /sprints/{id}/start|complete {move_open_to?}` · `PUT /sprints/{id}/items {add,remove}` · `GET /sprints/{id}/report` → burndown, burnup, velocity
`GET /boards/{id}/reports/time-in-status|cumulative-flow|cycle-time`
`GET /boards/{id}/export?format=csv|xlsx|json` · `POST /files` multipart `{file,object_type,object_id,column_key?}` · `GET /files/{id}/content?download` · `PATCH|DELETE /files/{id} {approved,annotations}` · `GET /files?object_type&object_id&board_id`
`GET|POST /boards/{id}/forms` · `PATCH|DELETE /forms/{id}` · public: `GET /public/forms/{token}` · `POST /public/forms/{token} {answers}`
`GET /search?q&types=` → `{results:[{type,id,title,subtitle,url}]}` · `GET /my-work` → `{buckets:{overdue,today,this_week,next_week,later,no_date}}` · `GET /trash` 

### Column value shapes (`cells`)
text long_text email phone link `"string"` (`link`,`email`,`phone` accept `{text,url|email|phone}`) · number rating progress `12.5` · status dropdown(single) `"optionId"` · dropdown(multi) tags `["optionId"]` · checkbox `true` · date `{"date":"2026-01-31","time":"09:00"?}` · timeline `{"start","end"}` · week `{"start","end"}` · hour `"14:30"` · people `[{"id","kind":"user|team"}]` · country `"DE"` · location `{"address","lat","lng"}` · color `"#rrggbb"` · timezone `"Europe/Berlin"` · vote `["userId"]` · time_tracking (computed from time_entries, minutes) · file (computed from files) · relation `["itemId"]` settings `{board_ids,multiple,two_way_column_id?}` · dependency `[{"id","type":"FS","lag":0}]` · record (link to any registry resource) `["id"]` settings `{resource}` · button settings `{label,color}` · doc `"docId"`
Read-only computed: formula `{expression,format}` · mirror `{relation_column,source_column,agg}` · rollup (subitems) `{source_column,agg}` · auto_number item_id created_log updated_log
Settings: status `{options:[{id,label,color,done?,position}]}` · dropdown `{options:[{id,label,color}],multiple}` · number `{unit,unit_position,decimals,footer:sum|avg|min|max|median|count|none}` · date `{with_time}` · rating `{max,icon}`
View settings: `{filter,sort,group_by,sub_group_by,hidden_columns,column_order,color_rules:[{filter,color,scope:row|cell,column}],date_column,end_column,kanban_column,card_columns,wip_limits,row_height,chart:{type,x,y,agg,stack},scale}`

## Collaboration (module `platform`)
`GET|POST /updates?object_type&object_id {object_type,object_id,parent_id?,body(rich JSON),body_text,mentions,assigned_to?}` · `PATCH|DELETE /updates/{id}` · `PUT /updates/{id}/reactions/{emoji}` toggles · `POST /updates/{id}/resolve|pin`
`GET /events?object_type&object_id&board_id&before&limit` activity feed with `actor_name` · `GET /events/stream` SSE: `data:{id,verb,object_type,object_id,board_id,actor_id}`
`GET /notifications?unread` → `{data,unread}` · `POST /notifications/read {ids?|all}` · `POST /notifications/{id}/snooze {until}|archive` · `PUT /subscriptions {object_type,object_id,on}` 
`GET /docs/{id}/versions` · `POST /docs/{id}/versions/{version}/restore`
`POST /share-links {object_type:document|doc|dashboard|board,object_id,access,password?,expires_at?}` → `{id,url}` · `GET /share-links?object_type&object_id` · `DELETE /share-links/{id}` · public: `POST /public/share/{token} {password?}` → content · `POST /public/share/{token}/decision {decision:accepted|declined,name}`

## Automation (module `automation`)
`GET|POST /automations?board_id` · `PATCH|DELETE /automations/{id}` · `POST /automations/{id}/test {item_id}` · `GET /automations/{id}/runs` · `GET /automations/catalog` → trigger/action types with field specs and recipes
Trigger `{type,...}`: item_created item_updated column_changed{column,from?,to?} status_changed name_changed item_moved{group_id?} subitem_created all_subitems_done update_posted date_arrives{column,offset_days,at} every{unit,interval,at,weekday?} form_submitted button_clicked{column} person_assigned file_added time_tracked record_changed{resource,field?,to?} webhook_received timer_stopped dependency_done
Conditions: filter AST over item cells. Actions (ordered, chained) `{type,...}`: set_column set_status set_date{offset_days} assign{people} round_robin{user_ids} clear_column create_item{board_id,group_id,name,cells} create_subitem duplicate_item move_to_group move_to_board archive_item delete_item notify{to,message} send_email{to,subject,body} post_update create_record{resource,values} update_record call_webhook{url,method,body} start_timer stop_timer create_doc connect_item increase_number shift_dependents. Text fields support `{item.name}`, `{column.key}`, `{user.name}`, `{today}`.
`GET|POST /webhooks {url,events,board_id?}` → secret once · `DELETE|PATCH /webhooks/{id}` · `GET /webhooks/{id}/deliveries` · `POST /webhooks/{id}/test`. Signature: `X-Keystead-Signature: t=<unix>,v1=<hmac-sha256 of "t.body">` · inbound: `POST /public/hooks/{token}`

## Business (module `business`)
`GET /documents/{id}/full` → `{document,lines,payments,company,contact,project,source,derived,org}` · `PUT /documents/{id}/lines [line]` replaces lines, recalculates · `POST /documents/{id}/send|approve|request-approval|accept|decline|void|mark-received` · `POST /documents/{id}/convert {to,line_ids?,percent?}` · `POST /documents/{id}/create-project {template_id?,with_tasks}` · `POST /documents/{id}/payments {amount,date,method,reference}` · `POST /documents/{id}/duplicate` · `POST /documents/{id}/remind`
`POST /invoices/from-work {project_id,from,to,group_by:person|work_type|item|none,include_expenses}` · `GET /projects/{id}/financials` → `{budget,quoted,actual_hours,billable_hours,labor_cost,expenses,bills,invoiced,paid,uninvoiced,wip,margin,margin_pct,budget_used_pct,phases,people}`
`POST /time/start {item_id?,project_id?,note?,work_type_id?}` · `POST /time/stop` · `GET /time/current` · `GET /time/week?user_id&start` → grid `{rows:[{item,project,work_type,days:{date:{minutes,entry_ids}}}],timesheet}` · `POST /timesheets/submit {week_start}` · `POST /timesheets/{id}/approve|reject {note}`
`GET /planner?from&to` → `{people:[{user,role,weekly_hours,days:{date:{capacity,booked,tentative,tasks,time_off}},bookings,time_off}],unassigned}` · `POST /time-off/{id}/approve|reject`
`GET /retainers/{id}/usage` · `POST /retainers/{id}/generate-periods`
`GET /reports/{name}?from&to&group_by&project_id&company_id&user_id`: utilization, billable, profitability, wip, revenue-forecast, revenue-recognition, receivables-aging, cash-flow, sales-pipeline, sales-performance, quoted-vs-actual, supplier-costs, time, team-performance, targets, detailed-financial → `{columns:[{key,label,format}],rows,totals,chart?}`; `&format=csv`
`GET /people` → people without cost rates (any member)

## Insight & ontology (module `insight`)
`POST /query {source:"board:<id>"|resource, measure:{agg:count|sum|avg|min|max|median|count_distinct,field}, group_by?:[{field,bucket?:day|week|month|quarter|year}], filter?, limit?, sort?}` → `{columns,rows}` · `GET /metrics/{key}/value?group_by&from&to`
Widgets `{type:number|bar|line|area|pie|donut|stacked_bar|battery|table|progress|goal|workload|list|text|embed|calendar|gantt|activity|report|funnel|gauge|countdown, settings:{query|report|metric|board_id,…}}`
`GET /ontology` → `{objects:[{key,name,plural,icon,color,description,synonyms,certified,source,properties,count}],links:[{key,name,inverse_name,from,to,cardinality,builtin,via}]}` · `GET /ontology/export?format=json-ld|json` · `GET /graph/{type}/{id}?depth=1..3` → `{nodes:[{id,type,title}],edges:[{from,to,key,name}]}`

## Migration (module `migrate`)
See `docs/MIGRATING.md`. Jobs are visible to their creator and admins. `status`: analyzing draft running done failed rolled_back.
`GET /import/sources` → `[{key,label,description,kind:file|api,accept?,help?,fields?:[{name,label,type:text|password,required,help}]}]`
`POST /import/analyze` multipart `{file,source?}` or `{source,credentials:{…},options?:{include_comments?}}` → Job. Long pulls answer `analyzing`; poll.
`GET /import/{id}` → Job `{id,job_id,source,name,kind,status,tables:[{name,rows,suggested_target,columns:[{name,sample:[…],suggested_type,suggested_target}]}],people:[{value,user_id,name}],mapping,stats:{total,processed,created,updated,skipped,failed,warnings},errors:[{table,row,column,message,severity:error|warning}],created_at,finished_at}` · `GET /import?limit` → `{data:[Job without tables, people and mapping],total}`
`POST /import/{id}/suggest {table,target,board_id?}` → `{columns:{name:{target,type?}}}`
`POST /import/{id}/run {mapping:{tables?:{name:{target:"board"|"skip"|resource,board_id?,workspace_id?,board_name?,match_by?,month_first?,columns:{name:target|{target,type?}}}},people?:{value:user_id|null}}}` → 202 `{job_id}`. Anything left out uses the suggestion; if `tables` is given, only those are imported.
Column targets — board: `name group parent id description comment new skip` or a column key (`field:<key>` if the key is one of those words); resource: a field, `id new skip`, `new` creates a custom field, admins only, `name` (contacts), `hours` (time_entries), `line:<field> paid` (documents).
`POST /import/{id}/rollback` → `{deleted:{type:n},kept}`; 409 unless done or failed. Updates to records that already existed are not undone.
`POST /import/bundle {source,records:[{type,external_id,data,refs?:{field:{type,external_id}}}],dry_run?}` → `{created,updated,unchanged,failed,errors:[{index,type,external_id,field,message,severity}],ids:[{type,external_id,id}],dry_run}`. Idempotent, any order, ≤5000 records. Types: any resource, plus `board group column item comment`.

`POST /mcp` Model Context Protocol, streamable HTTP, stateless JSON. Protocol versions 2026-07-28 (per-request `_meta`), 2025-11-25, 2025-06-18, 2025-03-26. Tools run with the caller's own token. Read-only tokens may also POST to `/mcp`, `/query` and `/boards/{id}/items/query`.
`GET /openapi.json`
