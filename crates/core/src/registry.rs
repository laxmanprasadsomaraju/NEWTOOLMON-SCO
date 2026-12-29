//! The resource registry: one declaration per business object.
//!
//! REST CRUD, permissions, the ontology, OpenAPI, MCP tools, CLI commands and import targets are all
//! derived from this list, so adding a field here adds it everywhere.
//!
//! Field DSL: `name:type`, with `!` = required on create, `~` = read-only (server-computed).
//! Types: text long int num money pct date datetime bool json tags uuid enum(a|b) ref(resource) refs(resource)
use crate::caps::Module;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", content = "of", rename_all = "snake_case")]
pub enum Kind { Text, Long, Int, Num, Money, Pct, Date, Datetime, Bool, Json, Tags, Uuid, Enum(Vec<&'static str>), Ref(&'static str), Refs(&'static str) }

#[derive(Debug, Clone, Serialize)]
pub struct Field { pub name: &'static str, #[serde(flatten)] pub kind: Kind, pub required: bool, pub readonly: bool }

#[derive(Debug, Clone, Serialize)]
pub struct Resource {
    /// URL segment and SQL table name.
    pub key: &'static str,
    pub singular: &'static str,
    pub label: &'static str,
    pub module: Module,
    pub icon: &'static str,
    pub title: &'static str,
    pub sort: &'static str,
    /// Non-managers may only write (and for `private_rows`, read) rows where this column is themselves.
    pub owner: Option<&'static str>,
    pub private_rows: bool,
    pub fields: Vec<Field>,
}

impl Resource {
    pub fn field(&self, name: &str) -> Option<&Field> { self.fields.iter().find(|f| f.name == name) }
}

fn parse(dsl: &'static str) -> Vec<Field> {
    dsl.split_whitespace().map(|tok| {
        let (name, ty) = tok.split_once(':').unwrap_or_else(|| panic!("bad field `{tok}`"));
        let (required, readonly) = (ty.ends_with('!'), ty.ends_with('~'));
        let ty = ty.trim_end_matches(['!', '~']);
        let arg = |p: &str| ty.strip_prefix(p).and_then(|s| s.strip_suffix(')'));
        let kind = if let Some(a) = arg("enum(") { Kind::Enum(a.split('|').collect()) }
            else if let Some(a) = arg("refs(") { Kind::Refs(a) }
            else if let Some(a) = arg("ref(") { Kind::Ref(a) }
            else { match ty {
                "text" => Kind::Text, "long" => Kind::Long, "int" => Kind::Int, "num" => Kind::Num, "money" => Kind::Money, "pct" => Kind::Pct,
                "date" => Kind::Date, "datetime" => Kind::Datetime, "bool" => Kind::Bool, "json" => Kind::Json, "tags" => Kind::Tags, "uuid" => Kind::Uuid,
                other => panic!("unknown field type `{other}`"),
            }};
        Field { name, kind, required, readonly }
    }).collect()
}

macro_rules! resources { ($( $key:literal $singular:literal $label:literal $module:ident $icon:literal $title:literal $sort:literal $([$owner:literal $private:literal])? { $dsl:literal } )*) => {
    vec![$({
        #[allow(unused_mut, unused_assignments)] let (mut owner, mut private_rows) = (None, false);
        $( owner = Some($owner); private_rows = $private; )?
        Resource { key: $key, singular: $singular, label: $label, module: Module::$module, icon: $icon, title: $title, sort: $sort, owner, private_rows, fields: parse($dsl) }
    }),*]
}}

pub static REGISTRY: LazyLock<Vec<Resource>> = LazyLock::new(|| resources! {
    // ── people ──
    "teams" "team" "Teams" Admin "users" "name" "name" { "name:text! description:long color:text icon:text" }
    "job_roles" "job_role" "Job roles" Finance "badge" "name" "name" { "name:text! bill_rate:money cost_rate:money color:text" }
    "job_levels" "job_level" "Levels" Finance "chevrons-up" "name" "position,name" { "name:text! position:num color:text bill_rate:money cost_rate:money" }
    "person_rates" "person_rate" "Prices of people" Finance "history" "id" "-starts_on" { "user_id:ref(users)! starts_on:date job_level_id:ref(job_levels) cost_rate:money bill_rate:money note:text change_id:uuid~" }
    "people_profiles" "people_profile" "People profiles" Finance "id-card" "department" "created_at" { "user_id:ref(users)! job_role_id:ref(job_roles) job_level_id:ref(job_levels) employment:enum(employee|freelancer) weekly_hours:num cost_rate:money bill_rate:money billable_target:pct skills:tags department:text manager_id:ref(users) start_date:date end_date:date location:text bio:long" }
    "holidays" "holiday" "Holidays" Resourcing "sun" "name" "date" { "name:text! date:date! calendar_id:ref(holiday_calendars) half_day:bool region:text" }
    "holiday_calendars" "holiday_calendar" "Holiday calendars" Resourcing "calendar-heart" "name" "name" { "name:text! country:text~ region:text~ is_default:bool source:enum(own|country|file)~" }
    "time_blocks" "time_block" "Blocked time" Resourcing "calendar-off" "name" "-start_date" { "name:text! note:text start_date:date! end_date:date! start_time:text end_time:text team_ids:refs(teams) user_ids:refs(users) lowers_hours:bool" }
    "work_schedules" "work_schedule" "Working hours" Resourcing "clock" "starts_on" "-starts_on" { "user_id:ref(users)! starts_on:date! hours:json day_start:text note:text" }
    // ── work ──
    "workspaces" "workspace" "Workspaces" Work "layers" "name" "position,name" { "name:text! description:long icon:text color:text visibility:enum(open|closed) position:num" }
    "folders" "folder" "Folders" Work "folder" "name" "position,name" { "name:text! workspace_id:ref(workspaces)! parent_id:ref(folders) color:text position:num" }
    "tags" "tag" "Tags" Work "tag" "name" "name" { "name:text! color:text" }
    "sprints" "sprint" "Sprints" Work "zap" "name" "start_date" { "board_id:ref(boards)! name:text! goal:long start_date:date end_date:date state:enum(planned|active|completed) capacity:num stats:json~" }
    "goals" "goal" "Goals" Work "target" "name" "due_date" { "name:text! description:long parent_id:ref(goals) owner_id:ref(users) team_id:ref(teams) start_date:date due_date:date status:enum(on_track|at_risk|off_track|done) color:text" }
    "key_results" "key_result" "Key results" Work "gauge" "name" "created_at" { "goal_id:ref(goals)! name:text! kind:enum(number|percent|currency|boolean|items|metric) start_value:num target_value:num current_value:num source:json owner_id:ref(users) weight:num" }
    "docs" "doc" "Docs" Work "file-text" "title" "position,-updated_at" { "kind:enum(doc|canvas|note) title:text icon:text cover:text workspace_id:ref(workspaces) parent_id:ref(docs) content:json content_text:long visibility:enum(main|private) object_type:text object_id:uuid version:int~ position:num locked:bool" }
    "dashboards" "dashboard" "Dashboards" Work "layout-dashboard" "name" "position,name" { "name:text! description:long workspace_id:ref(workspaces) visibility:enum(main|private) everyone:enum(view|edit|share) settings:json position:num" }
    "widgets" "widget" "Widgets" Work "bar-chart-3" "title" "y,x" { "dashboard_id:ref(dashboards)! type:text! title:text settings:json x:int y:int w:int h:int" }
    "saved_reports" "saved_report" "Saved reports" Work "chart-no-axes-combined" "name" "name" { "name:text! description:long type:text! settings:json! visibility:enum(main|private) everyone:enum(view|edit|share) every:enum(never|day|week|month) recipients:refs(users) attach:enum(none|pdf|xlsx) next_send:date~" }
    "templates" "template" "Templates" Work "copy" "name" "category,name" { "kind:enum(board|project|document|item|doc|dashboard|email) name:text! description:long category:text icon:text content:json! builtin:bool~" }
    "recurring_rules" "recurring_rule" "Recurring rules" Work "repeat" "name" "next_run" { "kind:enum(item|document)! name:text! template:json! rrule:json! next_run:date! end_date:date active:bool last_run_at:datetime~ runs:int~" }
    "favorites" "favorite" "Favorites" Work "star" "label" "position" ["user_id" true] { "user_id:ref(users) object_type:text! object_id:uuid! label:text url:text position:num" }
    // ── crm ──
    "companies" "company" "Companies" Crm "building-2" "name" "name" { "name:text! kind:enum(client|supplier|partner|lead|internal) email:text phone:text website:text vat_number:text reg_number:text industry:text size:text address:json currency:text payment_terms_days:int owner_id:ref(users) parent_id:ref(companies) tags:tags notes:long credit_limit:money rate_discount_pct:pct e_address:text buyer_reference:text e_invoice:bool score:int~" }
    "contacts" "contact" "Contacts" Crm "contact" "name" "first_name,last_name" { "first_name:text! last_name:text name:text~ company_id:ref(companies) email:text phone:text position:text birthday:date tags:tags owner_id:ref(users) notes:long marketing_consent:bool score:int~" }
    "pipelines" "pipeline" "Pipelines" Crm "git-branch" "name" "created_at" { "name:text! is_default:bool" }
    "deal_stages" "deal_stage" "Deal stages" Crm "milestone" "name" "position" { "pipeline_id:ref(pipelines)! name:text! color:text probability:int position:num kind:enum(open|won|lost)" }
    "deals" "deal" "Deals" Crm "handshake" "name" "position,-created_at" { "name:text! company_id:ref(companies) contact_id:ref(contacts) pipeline_id:ref(pipelines) stage_id:ref(deal_stages) value:money currency:text value_base:money~ probability:int expected_close:date closed_at:datetime~ lost_reason:text source:text owner_id:ref(users) tags:tags notes:long position:num score:int~" }
    "activities" "activity" "Activities" Crm "phone-call" "subject" "-starts_at" { "kind:enum(call|meeting|email|note|task) subject:text! body:long company_id:ref(companies) contact_id:ref(contacts) deal_id:ref(deals) starts_at:datetime ends_at:datetime done:bool owner_id:ref(users) attendee_ids:refs(users) project_id:ref(projects) phase_id:ref(project_phases) item_id:ref(items) work_type_id:ref(work_types) billable:bool place:text video_url:text all_day:bool private:bool shows_as:enum(busy|free) repeats:json series_id:ref(activities)~ reminders:json guests:json resource_ids:refs(bookable_resources)" }
    // ── projects ──
    "projects" "project" "Projects" Projects "briefcase" "name" "-created_at" { "name:text! number:text~ company_id:ref(companies) contact_id:ref(contacts) deal_id:ref(deals) board_id:ref(boards) manager_id:ref(users) status:enum(planned|active|on_hold|completed|cancelled) status_id:ref(project_statuses) health:enum(on_track|at_risk|off_track) billing:enum(time_materials|fixed|retainer|non_billable) start_date:date due_date:date completed_at:datetime~ budget_amount:money budget_hours:num cap_amount:money cap_then:enum(warn|approval|not_billable) cap_expenses:bool cap_levels:json rate_discount_pct:pct currency:text tags:tags color:text description:long" }
    "project_statuses" "project_status" "Project statuses" Projects "circle-dot" "name" "position,name" { "name:text! color:text counts_as:enum(planned|active|on_hold|completed|cancelled) position:num" }
    "project_phases" "project_phase" "Phases" Projects "flag" "name" "position,start_date" { "project_id:ref(projects)! name:text! start_date:date due_date:date budget_hours:num budget_amount:money cap_amount:money is_milestone:bool status:enum(planned|active|completed) position:num" }
    "project_members" "project_member" "Project members" Projects "user-plus" "id" "created_at" { "project_id:ref(projects)! user_id:ref(users)! job_role_id:ref(job_roles) job_level_id:ref(job_levels) bill_rate:money bill_per:enum(hour|day) day_hours:num discount_pct:pct cost_rate:money starts_on:date ends_on:date note:text" }
    "risks" "risk" "RAID log" Projects "shield-alert" "title" "-severity" { "project_id:ref(projects) kind:enum(risk|assumption|issue|dependency|decision|change_request) title:text! description:long severity:int likelihood:int owner_id:ref(users) mitigation:long status:enum(open|mitigating|closed) due_date:date cost_impact:money" }
    // ── resourcing & time ──
    "bookings" "booking" "Bookings" Resourcing "calendar-range" "note" "start_date" { "user_id:ref(users) job_role_id:ref(job_roles) project_id:ref(projects) item_id:ref(items) start_date:date! end_date:date! measure:enum(hours|share|total) hours_per_day:num share:pct total_hours:num tentative:bool note:text" }
    "bookable_resources" "bookable_resource" "Rooms and equipment" Resourcing "door-open" "name" "kind,name" { "name:text! kind:enum(room|equipment|vehicle|other) place:text seats:int note:text active:bool" }
    "time_off" "time_off_request" "Time off" Time "palmtree" "kind" "-start_date" ["user_id" false] { "user_id:ref(users) kind:enum(vacation|sick|parental|public_holiday|other) start_date:date! end_date:date! half_day:bool status:enum(requested|approved|rejected) reviewed_by:ref(users)~ note:text" }
    "leave_policies" "leave_policy" "Leave rules" Time "tree-palm" "kind" "kind,-from_year" { "kind:enum(vacation|sick|parental|public_holiday|other)! from_year:int! days:num! carry_max:num carry_until:text over:enum(block|warn) note:text" }
    "leave_allowances" "leave_allowance" "Leave of one person" Time "tree-palm" "kind" "-year" ["user_id" true] { "user_id:ref(users)! kind:enum(vacation|sick|parental|public_holiday|other)! year:int! days:num carried:num note:text" }
    "utilisation_targets" "utilisation_target" "Utilisation targets" Time "target" "id" "starts_on" ["user_id" true] { "user_id:ref(users) job_role_id:ref(job_roles) kind:enum(target|none|wider) pct:pct starts_on:date note:text" }
    "work_types" "work_type" "Work types" Time "hammer" "name" "name" { "name:text! billable:bool surcharge_pct:pct color:text" }
    "time_entries" "time_entry" "Time entries" Time "timer" "note" "-date,-created_at" ["user_id" true] { "user_id:ref(users) item_id:ref(items) project_id:ref(projects) phase_id:ref(project_phases) company_id:ref(companies) work_type_id:ref(work_types) date:date started_at:datetime ended_at:datetime minutes:int running:bool~ billable:bool note:text bill_rate:money~ cost_rate:money~ status:enum(planned|confirmed|approved|invoiced) document_line_id:ref(document_lines)~ origin:text~ review_note:text~" }
    "timesheets" "timesheet" "Timesheets" Time "clipboard-check" "week_start" "-week_start" ["user_id" true] { "user_id:ref(users) week_start:date! period_end:date~ status:enum(open|submitted|approved|rejected)~ submitted_at:datetime~ reviewed_by:ref(users)~ reviewed_at:datetime~ note:text" }
    "time_policies" "time_policy" "Rules for time" Time "scale" "id" "created_at" { "team_id:ref(teams) project_id:ref(projects) settings:json" }
    "timesheet_reminders" "timesheet_reminder" "Timesheet reminders" Time "bell-ring" "name" "name" { "name:text! enabled:bool about:enum(unsubmitted|incomplete) recipients:json settings:json" }
    // ── finance ──
    "documents" "document" "Financial documents" Finance "receipt-text" "number" "-issue_date,-created_at" { "kind:enum(quote|order|contract|invoice|prepayment_invoice|credit_note|purchase_order|bill)! number:text title:text status:enum(draft|pending_approval|approved|sent|viewed|accepted|declined|partially_paid|paid|overdue|void|received|closed) company_id:ref(companies) contact_id:ref(contacts) project_id:ref(projects) deal_id:ref(deals) retainer_id:ref(retainers) source_id:ref(documents)~ design_id:ref(document_designs) issue_date:date due_date:date promised_on:date currency:text fx_rate:num discount_pct:pct subtotal:money~ tax_total:money~ total:money~ cost_total:money~ paid_total:money~ balance:money~ total_base:money~ subtotal_base:money~ balance_base:money~ fx_manual:bool~ hours_total:num~ intro:long terms:long reference:text owner_id:ref(users) approved_by:ref(users)~ sent_at:datetime~ accepted_at:datetime~ accepted_by_name:text~ last_reminded_at:datetime~ allow_over:bool client_order_id:ref(client_orders) zero_tax:enum(reverse_charge|exempt|export|zero_rate|outside)~ zero_tax_text:text~" }
    "document_designs" "document_design" "Document designs" Finance "layout-template" "name" "created_at" { "name:text! description:long kinds:tags is_default:bool settings:json before:json after:json email_subject:text email_message:long reminder_subject:text reminder_message:long" }
    "document_lines" "document_line" "Document lines" Finance "list" "name" "position" { "document_id:ref(documents)! position:num section:text name:text! description:long product_id:ref(products) job_role_id:ref(job_roles) phase_id:ref(project_phases) ledger_account_id:ref(ledger_accounts) quantity:num unit:text unit_price:num unit_cost:num discount_pct:pct tax_rate:pct hours:num amount:money~ tax_amount:money~ optional:bool selected:bool supplier_id:ref(companies) source_line_id:uuid~ billing_part_id:ref(billing_parts)~" }
    "payments" "payment" "Payments" Finance "banknote" "reference" "-date" { "document_id:ref(documents)! date:date amount:money! method:enum(bank|card|cash|online|credit|other) reference:text credit_note_id:ref(documents)~" }
    "expenses" "expense" "Expenses" Time "wallet" "name" "-date" ["user_id" true] { "name:text! project_id:ref(projects) supplier_id:ref(companies) user_id:ref(users) date:date amount:money tax_amount:money currency:text fx_rate:num amount_base:money~ category:text billable:bool markup_pct:pct status:enum(draft|submitted|approved|rejected|reimbursed) document_line_id:ref(document_lines)~ file_id:ref(files) ledger_account_id:ref(ledger_accounts) note:text kind:enum(receipt|mileage|allowance) rate_id:ref(expense_rates) quantity:num unit_rate:num~ route:text paid_by:enum(person|company)" }
    "expense_rates" "expense_rate" "Mileage and daily rates" Time "route" "name" "kind,name,-starts_on" { "name:text! kind:enum(mileage|allowance)! country:text unit:enum(km|mi|day) rate:num! currency:text starts_on:date ends_on:date note:text" }
    "bank_accounts" "bank_account" "Bank accounts" Finance "landmark" "name" "name" { "name:text! iban:text bic:text holder:text currency:text is_default:bool active:bool note:text" }
    "bank_rules" "bank_rule" "Saved texts for bank lines" Finance "bookmark" "contains" "contains" { "contains:text! direction:enum(any|in|out) company_id:ref(companies) category:text project_id:ref(projects) name:text" }
    "products" "product" "Products & services" Finance "package" "name" "category,name" { "name:text! code:text kind:enum(service|product|expense) unit:text price:money cost:money tax_id:ref(taxes) job_role_id:ref(job_roles) ledger_account_id:ref(ledger_accounts) category:text description:long active:bool components:json" }
    "taxes" "tax" "Taxes" Finance "percent" "name" "rate" { "name:text! rate:pct! is_default:bool" }
    "ledger_accounts" "ledger_account" "Ledger accounts" Finance "book" "name" "code" { "code:text! name:text! kind:enum(income|cost|overhead)" }
    "exchange_rates" "exchange_rate" "Exchange rates" Finance "arrow-left-right" "currency" "-date" { "currency:text! date:date! rate:num!" }
    "rate_cards" "rate_card" "Rate cards" Finance "credit-card" "name" "name" { "name:text! currency:text company_id:ref(companies) is_default:bool valid_from:date valid_to:date change_id:uuid~" }
    "rates" "rate" "Rates" Finance "coins" "id" "created_at" { "rate_card_id:ref(rate_cards)! job_role_id:ref(job_roles) job_level_id:ref(job_levels) user_id:ref(users) work_type_id:ref(work_types) hourly:money!" }
    "rate_changes" "rate_change" "Price changes" Finance "trending-up" "name" "-starts_on" { "name:text! kind:enum(raise|reprice)~ starts_on:date~ settings:json~ result:json~ undone_at:datetime~ undone_by:ref(users)~" }
    "approval_rules" "approval_rule" "Approval rules" Finance "stamp" "name" "created_at" { "name:text! active:bool kinds:tags company_id:ref(companies) discount_over:pct margin_under:pct total_over:money steps:json remind_days:int" }
    "client_orders" "client_order" "Client orders" Finance "clipboard-list" "number" "end_date,number" { "company_id:ref(companies)! number:text! title:text amount:money! currency:text start_date:date end_date:date status:enum(active|closed) project_ids:refs(projects) owner_id:ref(users) levels:json warn_days:int note:text" }
    "billing_parts" "billing_part" "Billing plan" Finance "list-ordered" "name" "position" { "project_id:ref(projects)! name:text! position:num amount:money percent:num phase_id:ref(project_phases) due_on:date reached_on:date" }
    "retainers" "retainer" "Retainers" Finance "refresh-cw" "name" "name" { "name:text! company_id:ref(companies)! project_id:ref(projects) period:enum(week|month|quarter|year) start_date:date! end_date:date hours:num amount:money currency:text overage_rate:money rollover:bool rollover_cap:num auto_invoice:bool active:bool" }
    "retainer_periods" "retainer_period" "Retainer periods" Finance "calendar-check" "start_date" "start_date" { "retainer_id:ref(retainers)! start_date:date! end_date:date! hours:num! rolled_in:num~ used:num~ amount:money! invoice_id:ref(documents)~ overage_invoice_id:ref(documents)~ closed:bool~" }
    "budget_targets" "budget_target" "Targets" Finance "crosshair" "metric" "period_start" { "scope:enum(company|team|user) team_id:ref(teams) user_id:ref(users) metric:text! period_start:date! period_end:date! amount:money!" }
    // ── onboarding ── made and changed under /onboarding, so that versions, dates and people stay right; here they can be read and counted
    "onboarding_plans" "onboarding_plan" "Onboarding plans" Onboarding "route" "name" "name" { "name:text~ description:long~ purpose:enum(onboarding|new_role|project|leaving)~ status:enum(draft|live|archived)~ everybody:bool~ job_role_ids:refs(job_roles)~ job_level_ids:refs(job_levels)~ owner_id:ref(users)~ version:int~ published_at:datetime~ steps_count:int~ minutes:int~" }
    "onboarding_journeys" "onboarding_journey" "Onboarding journeys" Onboarding "footprints" "name" "-start_date" { "name:text~ user_id:ref(users)~ purpose:enum(onboarding|new_role|project|leaving)~ status:enum(waiting|active|paused|done|ended)~ start_date:date~ finished_on:date~ days:int~ on_time:bool~ plan_id:ref(onboarding_plans)~ plan_version:int~ plan_ids:refs(onboarding_plans)~ job_role_id:ref(job_roles)~ job_level_id:ref(job_levels)~ buddy_id:ref(users) manager_id:ref(users) steps_total:int~ steps_done:int~ late_count:int~ last_step_on:date~" }
    "onboarding_steps" "onboarding_step" "Onboarding steps" Onboarding "list-checks" "title" "due_on" { "title:text~ journey_id:ref(onboarding_journeys)~ user_id:ref(users)~ plan_id:ref(onboarding_plans)~ phase:text~ kind:enum(read|watch|do|confirm|questions|upload|meet|sign)~ status:enum(open|check|done|skipped|dropped)~ required:bool~ who:enum(newcomer|buddy|manager|person|role|team)~ due_on:date~ done_on:date~ days_late:int~ done_by:ref(users)~ minutes:int~ tries:int~" }
    // ── agreements ──
    "agreements" "agreement" "Agreements" Agreements "file-signature" "title" "-created_at" { "kind:enum(proposal|contract|nda|form|other) title:text! number:text~ status:enum(draft|pending_approval|approved|sent|viewed|partially_signed|completed|declined|expired|voided)~ lifecycle:enum(active|expiring|ended)~ visibility:enum(private|team) format:enum(rich|pdf) content:json variables:json file_id:ref(files) template_id:ref(agreement_templates) company_id:ref(companies) contact_id:ref(contacts) deal_id:ref(deals) project_id:ref(projects) document_id:ref(documents) owner_id:ref(users) collaborator_ids:refs(users) ordered:bool expires_at:datetime reminders:json subject:text message:long redirect_url:text kickoff:json effective_date:date end_date:date auto_renew:bool renewal_months:int notice_days:int renewal_date:date~ document_type:enum(general|employment|nda|sales|consumer|lease|real_estate|guarantee|power_of_attorney|will|family|loan|government|health|other) governing_law:text language:text signature_level:enum(simple|advanced|qualified) level_achieved:text~ level_declared_by:text~ provider_id:ref(signing_providers) sent_at:datetime~ completed_at:datetime~ version:int~ content_hash:text~ signed_file_id:ref(files)~ certificate_file_id:ref(files)~ tags:tags" }
    "agreement_templates" "agreement_template" "Agreement templates" Agreements "file-stack" "name" "category,name" { "name:text! description:long category:text format:enum(rich|pdf) content:json file_id:ref(files) roles:json fields:json settings:json builtin:bool~ archived:bool" }
    "agreement_recipients" "agreement_recipient" "Recipients" Agreements "user-pen" "name" "position,created_at" { "agreement_id:ref(agreements)! role:enum(signer|approver|viewer|cc) role_key:text name:text email:text phone:text contact_id:ref(contacts) user_id:ref(users) sign_order:int auth:enum(link|access_code|email_code|sms_code|account) country:text language:text meaning:enum(signed|approved|witnessed|reviewed|acknowledged) consent:json~ signature:json~ status:enum(waiting|sent|viewed|signed|declined|withdrawn|copied)~ sent_at:datetime~ viewed_at:datetime~ signed_at:datetime~ declined_at:datetime~ decline_reason:text~ reminded_at:datetime~ reminders_sent:int~ position:int" }
    "agreement_fields" "agreement_field" "Agreement fields" Agreements "text-cursor" "label" "position" { "agreement_id:ref(agreements)! recipient_id:ref(agreement_recipients) kind:enum(signature|initials|date|full_name|email|company|text|long_text|number|phone|checkbox|radio|select|multi_select|image|stamp|file)! label:text required:bool options:json default_value:json value:json~ page:int x:num y:num w:num h:num node_id:text condition:json validation:json position:num" }
    "clauses" "clause" "Clauses" Agreements "pilcrow" "name" "category,name" { "name:text! category:text content:json content_text:long~ locked:bool tags:tags" }
    "obligations" "obligation" "Obligations" Agreements "list-checks" "title" "due_date" { "agreement_id:ref(agreements)! title:text! owner_id:ref(users) due_date:date recurring:enum(monthly|quarterly|yearly) status:enum(open|done) item_id:ref(items)" }
    "rooms" "room" "Rooms" Agreements "door-open" "name" "-created_at" { "name:text! company_id:ref(companies) deal_id:ref(deals) welcome:long owner_id:ref(users) status:enum(open|won|lost|closed) allow_download:bool watermark:bool expires_at:datetime" }
    "room_entries" "room_entry" "Room entries" Agreements "list" "title" "position,created_at" { "room_id:ref(rooms)! kind:enum(agreement|document|file|link|note|milestone)! ref_id:uuid title:text url:text body:long due_date:date done:bool position:num" }
    "signing_providers" "signing_provider" "Signing providers" Admin "badge-check" "name" "name" { "name:text! kind:enum(csc) base_url:text! client_id:text levels:tags country:text status:enum(untested|ok|failed)~" }
    "disclosures" "disclosure" "Consent wording" Admin "scroll-text" "language" "language,-version" { "language:text! version:int~ text:long! reviewed_by:text active:bool" }
    // ── ontology ──
    "object_types" "object_type" "Object types" Ontology "shapes" "name" "name" { "key:text! name:text! plural:text description:long icon:text color:text parent_key:text synonyms:tags properties:json certified:bool owner_id:ref(users)" }
    "link_types" "link_type" "Link types" Ontology "link" "name" "name" { "key:text! name:text! inverse_name:text! from_type:text! to_type:text! cardinality:enum(one_one|one_many|many_one|many_many) description:long builtin:bool~" }
    "links" "link" "Links" Ontology "link-2" "type_key" "-created_at" { "type_key:text! from_type:text! from_id:uuid! to_type:text! to_id:uuid! data:json" }
    "metrics" "metric" "Metrics" Ontology "sigma" "name" "name" { "key:text! name:text! description:long source:text! measure:json! dimensions:tags filter:json format:text synonyms:tags certified:bool" }
    "custom_fields" "custom_field" "Custom fields" Admin "text-cursor-input" "name" "resource,position" { "resource:text! key:text! name:text! type:text! settings:json required:bool position:num" }
    // ── privacy ──
    "privacy_requests" "privacy_request" "Privacy requests" Privacy "inbox" "subject_email" "due_date" { "kind:enum(access|export|rectify|erase|restrict|object|portability|withdraw)! subject_email:text! subject_name:text place:text message:long received_on:date due_date:date status:enum(unconfirmed|open|done|refused)~ source:enum(form|staff)~ decision:long~ confirmed_at:datetime~ completed_at:datetime~ copy_until:datetime~" }
    "retention_rules" "retention_rule" "Retention rules" Privacy "calendar-x" "name" "name" { "name:text! object_type:enum(contacts|activities|documents|agreements|events|email_outbox|notifications|import_rows|privacy_requests)! counts_from:enum(created|last_activity|issued|ended|completed)! months:int! action:enum(erase|anonymise) reason:long active:bool previewed_at:datetime~ last_run_at:datetime~ last_count:int~" }
    "legal_holds" "legal_hold" "Legal holds" Privacy "lock" "name" "-created_at" { "name:text! reason:long person_email:text object_type:text object_id:uuid ends_on:date" }
    "processing_activities" "processing_activity" "Processing register" Privacy "clipboard-list" "name" "name" { "name:text! purpose:long people:long data:long recipients:long kept_where:long keep_for:long legal_basis:long security:long" }
    "breaches" "breach" "Breach log" Privacy "siren" "title" "-discovered_at" { "title:text! description:long discovered_at:datetime! assessed_at:datetime places:tags people_affected:int data_kinds:long high_risk:bool status:enum(open|closed) authority_told_at:datetime people_told_at:datetime actions:long" }
    "suppressions" "suppression" "Do-not-contact list" Privacy "mail-x" "email" "email" { "email:text! reason:enum(objected|withdrawn|unsubscribed|bounced|manual) note:long" }
});

/// Tables with bespoke endpoints; listed so refs to them resolve to a label and an ontology object.
/// (key, singular, label, module, icon, title column)
pub const SPECIAL: &[(&str, &str, &str, Module, &str, &str)] = &[
    ("users", "user", "People", Module::Work, "user", "name"),
    ("boards", "board", "Boards", Module::Work, "table", "name"),
    ("items", "item", "Items", Module::Work, "square-check", "name"),
    ("files", "file", "Files", Module::Work, "paperclip", "name"),
];

/// Rates and budgets inside resources that people without finance access can otherwise read.
pub const COMMERCIAL: &[(&str, &[&str])] = &[
    ("time_entries", &["bill_rate", "cost_rate", "document_line_id"]), ("projects", &["budget_amount", "cap_amount", "rate_discount_pct"]), ("companies", &["rate_discount_pct"]), ("work_types", &["surcharge_pct"]), ("person_rates", &["cost_rate", "bill_rate"]), ("job_levels", &["cost_rate", "bill_rate"]),
    ("project_phases", &["budget_amount", "cap_amount"]), ("project_members", &["bill_rate", "bill_per", "day_hours", "discount_pct", "cost_rate"]), ("risks", &["cost_impact"]),
];
pub fn commercial(resource: &str) -> &'static [&'static str] { COMMERCIAL.iter().find(|c| c.0 == resource).map_or(&[], |c| c.1) }

pub fn get(key: &str) -> Option<&'static Resource> { REGISTRY.iter().find(|r| r.key == key) }

/// Column used to label a referenced row, for registry and special tables alike.
pub fn title_of(key: &str) -> Option<&'static str> {
    get(key).map(|r| r.title).or_else(|| SPECIAL.iter().find(|s| s.0 == key).map(|s| s.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_ref_resolves_and_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for r in REGISTRY.iter() {
            assert!(seen.insert(r.key), "duplicate {}", r.key);
            assert!(r.title == "id" || r.field(r.title).is_some(), "{} title", r.key);
            for s in r.sort.split(',') { let s = s.trim_start_matches('-'); assert!(s == "created_at" || s == "updated_at" || r.field(s).is_some(), "{} sort {s}", r.key); }
            if let Some(o) = r.owner { assert!(r.field(o).is_some()); }
            for f in &r.fields {
                if let Kind::Ref(t) | Kind::Refs(t) = f.kind { assert!(title_of(t).is_some(), "{}.{} → {t}", r.key, f.name); }
            }
        }
    }
}
