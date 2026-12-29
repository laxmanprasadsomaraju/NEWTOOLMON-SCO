//! Where personal data can be. Every table is either described here or listed in [`NOTHING`]; a test compares this
//! with the database, so a new table can't be forgotten.
use std::sync::LazyLock;

/// What a column can say about a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum K {
    /// Their address; the row is about them.
    Email,
    /// Their address on a row that is about something else, or a list entry that has to outlive them as a hash.
    Addr,
    /// A member; the row is about them.
    Who,
    /// A member who is only named: creator, owner, approver.
    User, Users,
    /// A member in a record that can never change. The id says nothing once the account is gone.
    Trace,
    /// A contact the row is about, or only linked to.
    About, Contact,
    /// Belongs to the person the row is about.
    Own,
    /// Text or JSON written by people, which can name anyone.
    Text, Texts, Json,
    /// Hashes, tokens and keys: never shown, never exported.
    Secret,
    /// Computed from other columns.
    Computed,
    Nothing,
}

/// What erasing does to rows that are about the person. Mentions elsewhere are always replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rows {
    Delete,
    /// SQL assignments that empty the personal columns.
    Clear(&'static str),
    /// Machine copies: a row that mentions the person anywhere goes as a whole.
    DropMentions,
    /// Only references and mentions are replaced.
    Scrub,
    /// Handled by its own code, never by the general pass.
    Apart,
}

pub struct Table { pub name: &'static str, pub label: &'static str, pub rows: Rows, pub cols: Vec<(&'static str, K)> }
impl Table {
    pub fn of(&self, kinds: &[K]) -> Vec<&'static str> { self.cols.iter().filter(|c| kinds.contains(&c.1)).map(|c| c.0).collect() }
}

/// `column:kind`; a bare column holds nothing personal.
fn t(name: &'static str, label: &'static str, rows: Rows, cols: &'static str) -> Table {
    let cols = cols.split_whitespace().map(|c| { let (n, k) = c.split_once(':').unwrap_or((c, "")); (n, match k {
        "email" => K::Email, "addr" => K::Addr, "who" => K::Who, "user" => K::User, "users" => K::Users, "trace" => K::Trace, "about" => K::About, "contact" => K::Contact, "own" => K::Own,
        "text" => K::Text, "texts" => K::Texts, "json" => K::Json, "secret" => K::Secret, "computed" => K::Computed, "" => K::Nothing, o => panic!("{name}.{n}: unknown kind {o}") }) }).collect();
    Table { name, label, rows, cols }
}

/// Lists, settings and counters that aren't about people.
pub const NOTHING: &[&str] = &["counters", "ai_settings", "exchange_rates", "expense_rates", "server_runs", "taxes", "ledger_accounts", "job_roles", "job_levels", "work_types", "holidays", "holiday_calendars", "time_policies", "leave_policies", "pipelines", "deal_stages", "link_types", "rate_cards", "file_orphans", "restricted_records", "duplicate_index", "duplicate_keys", "org_domains", "security_log_heads", "agent_days", "agent_marks", "mail_apps", "logged_mails"];
/// Added to tenant tables by `std()`, so not repeated in every line below.
pub const STANDARD: &[(&str, K)] = &[("custom", K::Json), ("created_by", K::User)];

pub static MAP: LazyLock<Vec<Table>> = LazyLock::new(|| { use Rows::*; vec![
    // ── people ──
    t("contacts", "Contacts", Clear("first_name = 'Removed person', last_name = '', email = null, phone = null, position = null, birthday = null, tags = '{}', notes = null, custom = '{}', marketing_consent = false"),
        "first_name:own last_name:own name:computed email:email phone:own position:own tags:own owner_id:user notes:own score_rules:computed"),
    t("users", "Account", Apart, "email:email name:own password_hash:secret avatar_url:own color title:own phone:own timezone locale totp_secret:secret settings:own recovery_codes:secret"),
    t("memberships", "Membership", Delete, "user_id:who role grants bundle_grants reach reach_companies:computed reach_projects:computed"),
    t("agents", "Agents", Delete, "user_id:who name:own description:own color template rules:json status approver_id:user"),
    t("ai_connections", "Keys at model providers", Delete, "user_id:who provider address secret:secret model limits test_error"),
    t("assistant_chats", "Conversations with the assistant", Delete, "user_id:who title:text"),
    t("assistant_turns", "Questions to the assistant and its answers", Delete, "user_id:who question:text page answer:text sources:json cards:json checks:json status doing error model"),
    t("ai_uses", "What the assistant used", Clear("question = null"), "user_id:who kind provider model tools outcome question:own"),
    t("agent_requests", "What agents asked for", Delete, "user_id:who agent_id approver_id:user method path:text body:secret acts title:text preview:json fingerprint:secret status decided_by:user note:text answer:secret"),
    t("agent_calls", "Calls of agents", Scrub, "method path:text outcome note:text"),
    t("sessions", "Sign-ins", Delete, "token_hash:secret user_id:who method user_agent:own ip:own"),
    t("calendar_sources", "Connected calendars", Delete, "user_id:who provider name:own color address:secret host:own share emails:own enabled etag:secret modified read_at synced_at next_sync_at failures last_error"),
    t("mailboxes", "Connected mailboxes", Delete, "user_id:who provider email:own name:own secret:secret scopes used_at last_error"),
    t("score_rules", "Rules for scores", Scrub, "resource about name:text filter:json signal problem:text"),
    t("mail_series", "Email series", Scrub, "name:text note:text steps:json"),
    t("mail_runs", "Email series to a contact", Delete, "user_id:who contact_id:about status reason:text"),
    t("mail_run_mails", "Mails of a series", Scrub, "subject:text"),
    t("booking_links", "Booking links", Delete, "user_id:who token:secret name:own about:own place:own enabled minutes before_minutes after_minutes notice_minutes days_ahead hours"),
    t("booked_meetings", "Meetings booked by link", Clear("name = 'Removed person', email = null, note = null"), "user_id:user token:secret title:text place:text name:own email:email note:own timezone cancelled_at"),
    t("calendar_events", "Events of connected calendars", Delete, "user_id:who key:secret title:own starts_at ends_at all_day start_date end_date location:own url:own organizer:own attendees:own answer free private"),
    t("time_rules", "Own rules for logging time", Delete, "user_id:who name:own match:own skip billable note:own enabled position"),
    t("time_answers", "Answers about conflicts in time", Delete, "user_id:who key date action reason:own"),
    t("calendar_feeds", "Calendar address", Delete, "user_id:who token_hash:secret read_at"),
    t("api_tokens", "Access tokens", Delete, "user_id:who name:own token_hash:secret prefix:secret scope"),
    t("password_resets", "Password resets", Apart, "token_hash:secret user_id:who"),
    t("invites", "Invitations", Delete, "email:email role token_hash:secret invited_by:user bundle_ids:computed portal boards"),
    t("passkeys", "Passkeys", Apart, "user_id:who credential_id:secret data:secret name:own"),
    t("auth_ceremonies", "Sign-ins under way", Apart, "token_hash:secret kind user_id:who data:secret"),
    t("sso_identities", "Single sign-on accounts", Delete, "issuer subject:own user_id:who email:email"),
    t("directory_people", "People from the directory", Delete, "user_id:who external_id:own"),
    t("directory_members", "Groups from the directory", Delete, "user_id:who"),
    t("directory_groups", "Directory groups", Scrub, "source name:text external_id"),
    t("security_log", "Security log", Apart, "actor_id:trace source action object_type detail:json detail_hash prev_hash hash"),
    t("sso_connections", "Single sign-on settings", Apart, "name issuer client_id client_secret:secret scopes groups_claim required default_role default_bundles:computed test:json"),
    t("org_security", "Security settings", Apart, "ip_ranges tokens links guests exports stop_by look_for_updates log_url log_secret:secret log_error scim_hash:secret scim_prefix scim_old_hash:secret"),
    t("erasures", "Erasures to write down outside the database", Apart, "keys:secret"),
    t("org_stops", "Emergency stops", Scrub, "kind note:text started_by:user"),
    t("people_profiles", "People profiles", Delete, "user_id:who skills:own department:own manager_id:user location:own bio:own employment"),
    t("teams", "Teams", Scrub, "name description:text color icon"),
    t("team_members", "Team membership", Delete, "user_id:who"),
    t("workspace_members", "Workspace membership", Delete, "user_id:who access"),
    t("item_guests", "Items shown to people from outside", Delete, "user_id:who"),
    t("access_requests", "Requests for access", Delete, "user_id:who object_type note:text status deciders:computed decided_by:user"),
    t("board_members", "Board membership", Delete, "user_id:who access scope"),
    t("subscriptions", "Followed items", Delete, "user_id:who object_type"),
    t("favorites", "Favourites", Delete, "user_id:who object_type label:text url"),
    t("notifications", "Notifications", Delete, "user_id:who kind title:text body:text object_type url source_type earlier:json"),
    t("reactions", "Reactions", Delete, "user_id:who emoji"),
    // ── work ──
    t("workspaces", "Workspaces", Scrub, "name:text description:text icon color visibility"),
    t("folders", "Folders", Scrub, "name:text color"),
    t("boards", "Boards", Scrub, "name:text description:text icon color visibility item_name key_prefix permissions settings:json"),
    t("groups", "Board groups", Scrub, "name:text color"),
    t("columns", "Board columns", Scrub, "key name:text type description:text settings:json scope view_restricted_to:users"),
    t("items", "Board items", Scrub, "name:text cells:json description:json updated_by:user"),
    t("views", "Saved views", Scrub, "name:text type settings:json"),
    t("updates", "Comments", Scrub, "object_type body:json body_text:text mentions:users assigned_to:user"),
    t("files", "Files", Scrub, "object_type column_key name:text mime storage_key:secret sha256 annotations:json"),
    t("tags", "Tags", Scrub, "name:text color"),
    t("baselines", "Baselines", Scrub, "name:text snapshot:json"),
    t("sprints", "Sprints", Scrub, "name:text goal:text state stats:json"),
    t("templates", "Templates", Scrub, "kind name:text description:text category icon content:json"),
    t("forms", "Forms", Scrub, "title:text description:text token:secret settings:json"),
    t("share_links", "Share links", Scrub, "object_type token:secret password_hash:secret access embed stood:json held:json"),
    t("recurring_rules", "Recurring rules", Scrub, "kind name:text template:json rrule"),
    t("docs", "Docs", Scrub, "kind title:text icon cover content:json content_text:text visibility object_type"),
    t("doc_versions", "Older versions of docs", Scrub, "title:text content:json"),
    t("dashboards", "Dashboards", Scrub, "name:text description:text visibility everyone settings:json"),
    t("dashboard_shares", "Who may open a dashboard", Delete, "user_id:who level"), t("record_views", "How somebody lays out records behind figures", Delete, "user_id:who source view:json"), t("report_opens", "Who opened a dashboard or report", Delete, "object_type user_id:who source through:text"), t("addresses", "Readable addresses of dashboards and reports", Scrub, "object_type name:text"), t("report_versions", "Older versions of dashboards and reports", Scrub, "object_type source through:text action words:texts snapshot:json"), t("export_files", "Files made for download or mail", Delete, "user_id:who key_hash:secret name:text mime body"), t("dashboard_schedules", "Dashboards sent by email", Scrub, "user_id:user every format filters:json recipients:users outside:texts note:text last_result:text stood:json held:json"), t("report_authors", "Who changed dashboards and reports", Scrub, "object_type user_id:user"), t("filter_sets", "Filters kept on a dashboard", Delete, "user_id:who name:text choices:json"),
    t("report_folders", "Folders for dashboards and reports", Scrub, "name:text visibility everyone"), t("report_folder_items", "What lies in a folder", Scrub, "object_type"), t("report_shares", "Who may open a report or folder", Delete, "object_type user_id:who level"),
    t("widgets", "Dashboard widgets", Scrub, "type title:text settings:json"),
    t("goals", "Goals", Scrub, "name:text description:text owner_id:user status color"),
    t("key_results", "Key results", Scrub, "name:text kind source:json owner_id:user"),
    // ── clients ──
    t("companies", "Companies", Scrub, "name:text kind email:addr phone:text website:text vat_number reg_number e_address buyer_reference:text industry size address:json currency owner_id:user tags:texts notes:text score_rules:computed"),
    t("deals", "Deals", Scrub, "name:text contact_id:contact currency lost_reason:text source:text owner_id:user tags:texts notes:text score_rules:computed"),
    t("activities", "Calls, meetings and notes", Clear("subject = 'Removed', body = null, custom = '{}', guests = '[]', place = null, video_url = null"), "kind subject:own body:own contact_id:about owner_id:user attendee_ids:users guests:json place:text video_url:text shows_as repeats reminders reminded resource_ids:computed"),
    t("bookable_resources", "Rooms and equipment", Scrub, "name:text kind place:text note:text"),
    // ── projects and time ──
    t("projects", "Projects", Scrub, "name:text number contact_id:contact manager_id:user status health billing currency tags:texts color description:text portal cap_then cap_levels:json"),
    t("project_statuses", "Project statuses", Scrub, "name:text color counts_as"),
    t("project_phases", "Project phases", Scrub, "name:text status"),
    t("project_members", "Project members", Scrub, "user_id:user job_role_id job_level_id bill_rate bill_per day_hours discount_pct cost_rate starts_on ends_on note:text"),
    t("risks", "Risks", Scrub, "kind title:text description:text owner_id:user mitigation:text status"),
    t("bookings", "Bookings", Clear("note = null"), "user_id:who note:own measure"),
    t("time_off", "Time off", Delete, "user_id:who kind:own status reviewed_by:user note:own"),
    t("time_entries", "Time entries", Clear("note = null, review_note = null, origin = null"), "user_id:who note:own review_note:own origin:own status"),
    t("timesheets", "Timesheets", Clear("note = null, issues = '[]', reason = null"), "user_id:who status reviewed_by:user note:own issues:own reason:own"),
    t("timesheet_steps", "Who approves a timesheet", Scrub, "reviewer_id:user status decided_by:user"),
    t("timesheet_reminders", "Reminders for time", Scrub, "name:text about recipients:json settings:json ran"),
    t("leave_allowances", "Leave somebody has", Delete, "user_id:who kind year days carried note:own"),
    t("utilisation_targets", "Utilisation targets", Delete, "user_id:who kind pct starts_on note:own"),
    t("person_rates", "Prices of people", Delete, "user_id:who starts_on job_level_id cost_rate bill_rate note:own change_id"),
    t("person_salaries", "Salaries somebody chose to keep", Delete, "user_id:who secret:secret changed_by:user changed_at"),
    t("rate_changes", "Price changes for many", Scrub, "name:text settings:json result:json undone_by:user undone_at starts_on kind"),
    t("job_role_history", "Job roles over time", Delete, "user_id:who since"),
    t("timesheet_nudges", "Reminders sent", Delete, "user_id:who"),
    t("work_schedules", "Working hours", Delete, "user_id:who hours:own day_start:own note:own"),
    t("holiday_calendar_people", "Who has which holidays", Delete, "user_id:who"),
    t("time_blocks", "Blocked time", Scrub, "name:text note:text start_time end_time team_ids:computed user_ids:users"),
    t("approval_rules", "Approval rules", Scrub, "name:text kinds steps:json"),
    t("stand_ins", "Who stands in for whom", Delete, "user_id:who stand_in_id:user"),
    t("cover_plans", "Who covers for whom", Delete, "user_id:who status note:own said_yes:users decided_by:user opened:json"),
    t("cover_pieces", "What a colleague covers", Scrub, "kind object_type choice to_ids:users state why before:json after:json"),
    t("onboarding_plans", "Onboarding plans", Scrub, "name:text description:text purpose icon status job_role_ids:computed job_level_ids:computed owner_id:user draft:json ready_key"),
    t("onboarding_versions", "Published onboarding plans", Scrub, "content:json note:text"),
    t("onboarding_journeys", "Onboarding", Delete, "user_id:who email:email name:own purpose status start_date:own finished_on:own ended_on:own why:own versions buddy_id:user manager_id:user helper_ids:users plan_ids:computed note:own"),
    t("onboarding_steps", "Onboarding steps", Delete, "user_id:who title:text content:json kind phase:text who owner_ids:users approver approver_id:user done_by:user status why:own note:own done_on:own confirmed:own"),
    t("onboarding_answers", "Answers to onboarding questions", Delete, "user_id:who answers:own points:own out_of passed:own"),
    t("onboarding_faq", "Onboarding questions that were kept", Scrub, "question:text answer:text source:json status answered_by:user"),
    t("onboarding_told", "Onboarding reminders sent", Delete, "user_id:who day"),
    t("client_orders", "Client orders", Scrub, "number title:text currency status project_ids:computed owner_id:user levels:json note:text"),
    t("billing_parts", "Billing plans", Scrub, "name:text"),
    t("retainers", "Retainers", Scrub, "name:text period currency"),
    t("rates", "Rates", Scrub, "user_id:user"),
    t("budget_targets", "Targets", Scrub, "scope user_id:user metric"),
    // ── money ──
    t("documents", "Quotes, invoices and other financial documents", Scrub, "kind number title:text status contact_id:contact currency intro:text terms:text reference:text owner_id:user approved_by:user accepted_by_name:text kept_contact:text kept_company:json kept_design:json kept_order grid:json zero_tax zero_tax_text:text"),
    t("document_designs", "Document designs", Scrub, "name:text description:text kinds settings:json before:json after:json email_subject:text email_message:text reminder_subject:text reminder_message:text"),
    t("document_lines", "Document lines", Scrub, "section:text name:text description:text unit grid_key"),
    t("payments", "Payments", Scrub, "method reference:text"),
    t("expenses", "Expenses", Clear("note = null, route = null"), "name:text user_id:who currency category status note:own kind route:own paid_by"),
    t("bank_accounts", "The organisation's bank accounts", Scrub, "name:text iban bic holder:text currency note:text"),
    t("bank_imports", "Bank statements", Scrub, "file_name:text format columns:json"),
    t("bank_lines", "Lines of bank statements", Scrub, "currency name:text text:text reference:text other_hint:secret other_hash:secret format print:secret status reason:text done_by:user"),
    t("bank_matches", "What bank lines were booked as", Scrub, "kind was"),
    t("bank_rules", "Saved texts for bank lines", Scrub, "contains:text direction category name:text"),
    t("bank_details", "Bank details of suppliers and staff", Delete, "user_id:who holder:text secret:secret hint:own hash:secret bic changed_by:user"),
    t("bank_detail_changes", "Changes of bank details", Delete, "user_id:who before_hint:own after_hint:own note:own"),
    t("commission_rules", "Commission rules", Scrub, "name:text user_id:user who earned of note:text"),
    t("commission_runs", "Commission statements", Scrub, "user_id:who currency note:text"),
    t("commission_lines", "Lines of commission statements", Scrub, "user_id:who who kind number client:text rule:text of"),
    t("payment_runs", "Payment runs", Scrub, "number currency status note:text changed_by:user asked_by:user approved_by:user exported_by:user sent_back:text"),
    t("payment_run_items", "Payments in a run", Scrub, "code text:text payee:text secret:secret hint:secret hash:secret bic warning"),
    t("products", "Products and services", Scrub, "name:text code kind unit category description:text components:json"),
    t("approvals", "Approvals", Clear("note = null"), "object_type approver_id:who stand_in_for:user status reason note:own"),
    // ── agreements: what was sent can't change without losing its proof, so signers are handled in `signers.rs` ──
    t("agreements", "Agreements", Scrub, "kind title:text number status visibility format content:json variables:json contact_id:contact owner_id:user collaborator_ids:users reader_ids:computed reminders subject:text message:text redirect_url:text kickoff:json document_type governing_law language signature_level level_achieved level_declared_by:text content_hash approved_hash evidence_head tags:texts request_key:computed"),
    t("agreement_recipients", "People asked to sign", Scrub, "role role_key:text name:own email:email phone:own contact_id:about user_id:who auth country:own language:own meaning consent:own signature:own status decline_reason:own"),
    t("agreement_fields", "Fields in agreements", Scrub, "kind label:text options:json default_value:json value:json node_id condition validation"),
    t("agreement_progress", "Answers of people still signing", Apart, "field_values:json"),
    t("agreement_versions", "Sent versions of agreements", Apart, "snapshot:json content_hash pdf_sha256"),
    t("agreement_events", "Signing evidence", Apart, "kind actor_id:trace data:json personal:json prev_hash hash"),
    t("agreement_views", "Reading times", Apart, "pages"),
    t("agreement_templates", "Agreement templates", Scrub, "name:text description:text category format content:json roles:json fields:json settings:json"),
    t("agreement_codes", "Access codes", Apart, "access_code_hash:secret"),
    t("agreement_links", "Signing links", Apart, "token_hash:secret kind code_hash:secret grant_hash:secret grant_method"),
    t("agreement_form_links", "Links to agreement forms", Scrub, "token_hash:secret run_as:user"),
    t("agreement_jobs", "Agreement work in progress", Apart, "kind error:text"),
    t("signing_providers", "Signing providers", Scrub, "name:text kind base_url client_id levels country status"),
    t("signing_secrets", "Provider secrets", Apart, "client_secret:secret"),
    t("signing_settings", "Signing settings", Apart, "identity:secret certificate:secret timestamp_url keep_ip sms_url sms_secret:secret"),
    t("signing_sessions", "Signing sessions", Apart, "state_hash:secret data:secret"),
    t("disclosures", "Signing notices", Scrub, "language text:text reviewed_by:text"),
    t("clauses", "Clauses", Scrub, "name:text category content:json content_text:text tags:texts"),
    t("obligations", "Follow-up from agreements", Scrub, "title:text owner_id:user recurring status"),
    t("rooms", "Rooms", Scrub, "name:text welcome:text owner_id:user status"),
    t("room_entries", "Room contents", Scrub, "kind title:text url:text body:text"),
    t("room_links", "Links to rooms", Apart, "token_hash:secret password_hash:secret grant_hash:secret"),
    t("room_events", "Visits to rooms", Clear("name = null, email = null, ip = null, agent = null, body = null"), "kind name:own email:email ip:own agent:own body:own"),
    // ── access and the client portal ──
    t("access_bundles", "Access bundles", Scrub, "name:text description:text color grants reach company_ids:computed project_ids:computed"),
    t("bundle_holders", "Who has which bundle", Delete, "user_id:who"),
    t("portal_people", "Client logins", Delete, "user_id:who invited_by:user project_ids:computed"),
    t("portal_messages", "Messages with clients", Scrub, "body:text file_ids:computed"),
    t("formulas", "Formulas kept for a table", Scrub, "source key name:text description:text formula:text kind editors:users"), t("formula_authors", "Who changed formulas kept for a table", Scrub, "user_id:user"),
    t("saved_reports", "Saved reports", Scrub, "name:text description:text type settings:json visibility everyone every attach recipients:users"),
    // ── model ──
    t("object_types", "Object types", Scrub, "key name plural description:text icon color parent_key synonyms properties:json owner_id:user"),
    t("schema_changes", "Changes to the data model", Scrub, "type_key field_key action source before:json after:json effect:json"),
    t("links", "Links", Scrub, "type_key from_type to_type data:json"),
    t("metrics", "Metrics", Scrub, "key name:text description:text source measure:json dimensions filter:json format synonyms"),
    t("custom_fields", "Custom fields", Scrub, "resource key name:text type settings:json"),
    // ── machinery ──
    t("orgs", "Organisation settings", Scrub, "name slug base_currency timezone settings:json default_reach"),
    t("events", "Activity log", Scrub, "actor_id:user source verb object_type title:text data:json"),
    t("email_outbox", "Sent and waiting email", Delete, "to_email:email cc:texts bcc:texts file_ids:computed subject:text body_text:text body_html:text status error:text related_type purpose unsubscribe:secret"),
    t("automations", "Automations", Scrub, "name:text description:text trigger:json conditions:json actions:json last_error:text run_as:user state:json hook_hash:secret kind folder:text flow:json triggers:json draft:json settings:json"),
    t("automation_versions", "Workflow versions", Scrub, "triggers:json conditions:json flow:json settings:json note:text published_by:user"),
    t("automation_runs", "Automation runs", Scrub, "dedupe_key status detail:json object_type title:text state:json wait_for:json error:text"),
    t("automation_run_steps", "Workflow steps", Scrub, "path step_id type status summary:text detail:json"),
    t("workflow_approvals", "Workflow approvals", Scrub, "step_path title:text message:text object_type rule status note:text"),
    t("workflow_approvers", "Workflow approvers", Scrub, "user_id:user decision note:text"),
    t("alerts", "Alerts", Scrub, "name:text kind owner_id:user recipients:json settings:json channels chat_url:secret chat_format last_error:text"),
    t("alert_states", "Alert states", Delete, "reader:who key"),
    t("notification_mail", "Mail waiting for a summary", Delete, "user_id:who kind title:text body:text object_type url source_type"),
    t("webhooks", "Webhooks", Scrub, "url:text secret:secret events"),
    t("webhook_deliveries", "Webhook deliveries", DropMentions, "payload:json error:text url:text method"),
    t("import_jobs", "Imports", Scrub, "source name:text status mapping:json stats errors:json kind tables:json people:json"),
    t("idempotency_keys", "Requests answered in the last day", Delete, "user_id:who key request:secret status answer:secret"),
    t("bulk_jobs", "Large files loaded", Scrub, "target name:text format operation options:json status message:text"),
    t("bulk_rejects", "Rows a large file could not load", DropMentions, "field message:text data:json"),
    t("import_rows", "Rows waiting to be imported", DropMentions, "data:json"),
    t("external_ids", "Ids in the tool data came from", DropMentions, "source external_type external_id:text object_type"),
    // Reasons say which fields are alike, not what is in them.
    t("duplicate_rules", "Rules for finding duplicates", Scrub, "object_type on_create fields updated_by:user"),
    t("context_notes", "What people wrote about the data", Scrub, "about kind title:text body:text synonyms:texts query:json owner_id:user certified_by:user certified_text:text certified_via origin origin_name:text"),
    t("context_history", "Earlier versions of notes about the data", Scrub, "about kind action before:json after:json origin origin_name:text"),
    t("context_systems", "Systems used outside, described only", Scrub, "key name:text kind link:text description:text restricted origin origin_name:text"), t("context_tables", "Tables of systems outside, described only", Scrub, "system_id key name:text item_name:text description:text fields:json origin origin_name:text"), t("context_links", "How tables outside belong to ours", Scrub, "from_ref to_ref name:text same cardinality pairs:json description:text origin origin_name:text"),
    t("duplicate_pairs", "Possible duplicates", Scrub, "object_type level reasons dismissed_by:user"),
    t("merges", "Merged records", Delete, "object_type from_id:about into_id:contact title:text moves:json before:json undone_by:user"),
    // ── privacy ──
    t("privacy_requests", "Privacy requests", Clear("subject_email = null, subject_name = null, message = null, decision = null, custom = '{}'"), "kind subject_email:email subject_name:own place message:own status source decision:own"),
    t("privacy_codes", "Confirmation codes", Scrub, "email:addr email_hash:secret code_hash:secret tokens:secret"),
    t("suppressions", "Do-not-contact list", Scrub, "email:addr email_hash:secret reason note:text"),
    t("restrictions", "Restrictions", Delete, "email:email email_hash:secret reason:text"),
    t("legal_holds", "Legal holds", Scrub, "name:text reason:text person_email:addr object_type"),
    t("retention_rules", "Retention rules", Scrub, "name:text object_type counts_from action reason:text"),
    t("processing_activities", "Processing register", Scrub, "key name:text purpose:text people:text data:text recipients:text kept_where:text keep_for:text legal_basis:text security:text"),
    t("breaches", "Breach log", Scrub, "title:text description:text places data_kinds:text status actions:text"),
] });
