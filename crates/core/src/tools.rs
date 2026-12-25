//! The agent tool table. One entry per tool says what it does, what it takes and which HTTP call it is,
//! so the MCP server, `keystead mcp` and `keystead call` can never disagree with the API or each other.
//!
//! Parameter DSL: `name:type` with `!` = required. Types: string int number bool object any strings objects enum(a|b).
//! `{name}` in the path takes that argument; the rest go to the query string for GET/DELETE, else the JSON body.
//! `$resource`, `$filter` and `$cells` stand for the long shared descriptions.
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect { Read, /** Adds or changes data. */ Write, /** Can remove or overwrite data. */ Destructive }

#[derive(Debug, Clone, Copy)]
pub enum Body { /** Every remaining argument, by name. */ Rest, /** This argument's value is the whole body. */ Arg(&'static str) }

#[derive(Debug, Clone)]
pub struct Param { pub name: &'static str, pub ty: Ty, pub required: bool, pub help: &'static str }
#[derive(Debug, Clone, PartialEq)]
pub enum Ty { String, Int, Number, Bool, Object, Any, Strings, Objects, Enum(Vec<&'static str>) }

#[derive(Debug, Clone)]
pub struct Tool {
    pub name: &'static str, pub title: &'static str, pub description: &'static str,
    pub method: &'static str, pub path: &'static str, pub effect: Effect, pub idempotent: bool,
    pub body: Body, pub params: Vec<Param>,
    /// Arguments the tool always sends, e.g. a small page size that suits a model's context.
    pub defaults: &'static [(&'static str, i64)],
}

/// An HTTP call relative to `/api/v1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Call { pub method: &'static str, pub path: String, pub body: Option<Value> }

fn params(spec: &'static [(&'static str, &'static str)]) -> Vec<Param> {
    spec.iter().map(|(sig, help)| {
        let (name, ty) = sig.split_once(':').unwrap_or_else(|| panic!("bad parameter `{sig}`"));
        let (ty, required) = match ty.strip_suffix('!') { Some(t) => (t, true), None => (ty, false) };
        let ty = match ty {
            "string" => Ty::String, "int" => Ty::Int, "number" => Ty::Number, "bool" => Ty::Bool, "object" => Ty::Object, "any" => Ty::Any, "strings" => Ty::Strings, "objects" => Ty::Objects,
            o => Ty::Enum(o.strip_prefix("enum(").and_then(|x| x.strip_suffix(')')).unwrap_or_else(|| panic!("bad type `{o}`")).split('|').collect()),
        };
        Param { name, ty, required, help }
    }).collect()
}

macro_rules! tools { ($( $name:literal $title:literal $effect:ident $method:literal $path:literal $(body $arg:literal)? $(defaults $d:tt)? $desc:literal { $($sig:literal $help:literal)* } )*) => {
    vec![$({
        #[allow(unused_mut, unused_assignments)] let (mut body, mut defaults) = (Body::Rest, &[] as &'static [(&'static str, i64)]);
        $( body = Body::Arg($arg); )?
        $( defaults = &$d; )?
        Tool { name: $name, title: $title, description: $desc, method: $method, path: $path, effect: Effect::$effect,
            idempotent: matches!($method, "GET" | "PATCH" | "PUT" | "DELETE") || matches!(Effect::$effect, Effect::Read), body, params: params(&[$(($sig, $help)),*]), defaults }
    }),*]
}}

const FILTER: &str = r#"Filter tree, e.g. {"and":[{"field":"status","op":"eq","value":"active"},{"or":[…]}]}. A single {"field","op","value"} also works; {"not":…} negates. ops: eq ne gt gte lt lte contains not_contains starts_with in not_in (value: list) empty not_empty (no value) between ([from,to]) within (dates: today tomorrow yesterday overdue this_week next_week last_week this_month next_month last_month this_year, {"next_days":7}, {"last_days":30})."#;
const RESOURCE: &str = "Resource key such as companies, contacts, deals, projects, time_entries, documents, products, goals. get_schema lists them all.";
const CELLS: &str = r#"Values keyed by column key (from get_board). Shapes: text/long_text/link/email/phone "string"; number/rating/progress 12.5; status or single dropdown "optionId" (ids are in the column's settings.options, not the label); tags and multi dropdown ["optionId"]; checkbox true; date {"date":"2026-01-31","time":"09:00"}; timeline {"start","end"}; people [{"id":"userId","kind":"user"}]; relation ["itemId"]; dependency [{"id":"itemId","type":"FS","lag":0}]; record ["recordId"]. null clears a value. Formula, mirror, rollup and time_tracking columns are read-only."#;

pub static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let mut t = tools! {
    // ── orientation ──
    "whoami" "Who am I" Read "GET" "/auth/me" "Returns the signed-in user, organisation (currency, timezone, work week), role and which modules can be read or written. Call this first to learn whose data you are working with and to get your own user id." {}
    "find_control" "Find a button or field in the web app" Read "GET" "/ui-map" "For agents that drive the web app in a browser: finds the permanent id of a button, link, field, tab or menu option, and the pages it is on. Click it with the returned selector. Prefer the other tools when one does the job directly." { "q:string!" "What the control says or does, e.g. save report." "page:string" "Only controls on this page, e.g. /projects/123." }
    "how_to" "How to do something in the product" Read "GET" "/guides" "Explains the product: step-by-step guides for whole jobs (quote to project, billing, signing, planning) and what each page is for. Use it when somebody asks how something works, and give them the guide's url." { "q:string" "What they want to do, e.g. invoice tracked time. Leave empty to list everything." }
    "get_setup_status" "What is still to be set up" Read "GET" "/setup" "Shows which first steps are done for the organisation (admins only) and for you: people, access, boards, import, rates, email, signing and more." {}
    "get_schema" "List record types and fields" Read "GET" "/schema" "Lists every record type (resource) you can read with its fields, types, required and read-only flags, and whether you may write it. Call it before creating or filtering records so field names and enum values are right." {}
    "search" "Search everything" Read "GET" "/search" "Full-text search across items, boards, docs, companies, contacts, deals, projects and documents. Use it to turn a name the user mentions into an id." { "q:string!" "Words to look for." "types:string" "Comma-separated types to limit to, e.g. item,company,project." }
    "list_people" "List people" Read "GET" "/people" "Lists the people in the organisation with their ids. Use it to resolve a name to a user id before assigning work." {}
    // ── records ──
    "list_records" "List records" Read "GET" "/r/{resource}" defaults [("limit", 25)] "Lists records of one type with filtering, search, sorting and paging. Returns {data,total}. References are ids; their names are in each row's `_labels`." { "resource:string!" "$resource" "filter:object" "$filter" "q:string" "Text search over the record's text fields." "sort:string" "Comma-separated fields, `-` prefix for descending, e.g. -created_at,name." "limit:int" "Page size, 25 by default, 1000 at most." "offset:int" "Rows to skip." "trashed:bool" "List deleted records instead." }
    "get_record" "Get a record" Read "GET" "/r/{resource}/{id}" "Gets one record by id, with the names of referenced records in `_labels`." { "resource:string!" "$resource" "id:string!" "Record id." }
    "create_record" "Create a record" Write "POST" "/r/{resource}" body "data" "Creates one record. Check get_schema for the fields. Dates are YYYY-MM-DD, date-times RFC 3339, money plain numbers, references ids of existing records. Custom field values go under `custom`. For board items use create_item instead." { "resource:string!" "$resource" "data:object!" "Field values, e.g. {\"name\":\"Globex\",\"kind\":\"client\"}." }
    "update_record" "Update a record" Destructive "PATCH" "/r/{resource}/{id}" body "data" "Changes the given fields of one record and leaves the rest alone. null clears an optional field." { "resource:string!" "$resource" "id:string!" "Record id." "data:object!" "Only the fields to change." }
    "delete_record" "Delete a record" Destructive "DELETE" "/r/{resource}/{id}" "Moves one record to the trash. It can be brought back with restore_record." { "resource:string!" "$resource" "id:string!" "Record id." }
    "restore_record" "Restore a record" Write "POST" "/r/{resource}/{id}/restore" "Brings a deleted record back from the trash." { "resource:string!" "$resource" "id:string!" "Record id." }
    // ── boards ──
    "list_boards" "List boards" Read "GET" "/boards" "Lists the boards you can open, with ids and workspace." { "workspace_id:string" "Only boards in this workspace." "archived:bool" "List archived boards instead." }
    "get_board" "Get a board's structure" Read "GET" "/boards/{id}" "Returns a board with its groups, columns (key, type and settings, including status option ids), views and members. Always call this before reading or writing cells: cells are keyed by column key and statuses are option ids." { "id:string!" "Board id." }
    "make_object_board" "Make a place for own objects" Write "POST" "/object-types/{id}/board" "Turns an object type into a board: each property becomes a column that people can fill in, and properties added later appear by themselves. Create the type first with create_record resource=object_types." { "id:string!" "Object type id; list_records with resource=object_types shows them." "name:string" "Board name; the type's plural if left out." "workspace_id:string" "Workspace id; the first one if left out." }
    "create_board" "Create a board" Write "POST" "/boards" "Creates a board, optionally from a template key or id." { "name:string!" "Board name." "workspace_id:string!" "Workspace id; list_records with resource=workspaces shows them." "template:string" "Template key or id." "visibility:enum(main|private|shareable)" "main = everyone in the workspace, private = invited people only." "item_name:string" "What a row is called, e.g. Task, Bug, Candidate." "folder_id:string" "Folder id." "object_type_id:string" "Ontology object type the rows represent." }
    "create_group" "Add a group to a board" Write "POST" "/boards/{board_id}/groups" "Adds a group (a section of rows) to a board." { "board_id:string!" "Board id." "name:string!" "Group name." "color:string" "Hex colour, e.g. #30a46c." }
    "create_column" "Add a column to a board" Write "POST" "/boards/{board_id}/columns" "Adds a column. Types: text long_text number status dropdown tags people date timeline checkbox link email phone rating progress relation dependency record formula mirror rollup time_tracking file country location color hour week timezone vote doc button auto_number created_log updated_log." { "board_id:string!" "Board id." "name:string!" "Column name." "type:string!" "Column type." "settings:object" "status: {\"options\":[{\"id\",\"label\",\"color\",\"done\"}]}; dropdown: the same plus \"multiple\"; number: {\"unit\",\"decimals\",\"footer\"}; relation: {\"board_ids\":[…],\"multiple\":true}; formula: {\"expression\"}." "scope:enum(item|subitem)" "Whether rows or subitems get the column. Default item." "after:string" "Id of the column to insert after." }
    "query_items" "Query board items" Read "POST" "/boards/{board_id}/items/query" defaults [("limit", 25)] "Finds items on one board. Returns {data,total}; each item has cells and computed values keyed by column key. Filter on column keys or name, group_id, created_at, updated_at, created_by, parent_id." { "board_id:string!" "Board id." "filter:object" "$filter" "q:string" "Text to find in names and text cells." "sort:objects" "[{\"field\":\"due\",\"desc\":false}]" "group_id:string" "Only this group." "parent_id:string" "Only subitems of this item." "include_subitems:bool" "Return subitems as rows too." "archived:bool" "Archived items instead." "limit:int" "Page size, 25 by default." "offset:int" "Rows to skip." }
    "get_item" "Get an item" Read "GET" "/items/{id}" "Gets one item with cells, computed values and its version number." { "id:string!" "Item id." }
    "create_item" "Create an item" Write "POST" "/boards/{board_id}/items" "Creates an item (task, bug, …) on a board, or a subitem when parent_id is given. Call get_board first for column keys and option ids." { "board_id:string!" "Board id." "name:string!" "Item name." "group_id:string" "Group to put it in; the first group by default." "parent_id:string" "Parent item id, to create a subitem." "cells:object" "$cells" }
    "update_item" "Update an item" Destructive "PATCH" "/items/{id}" "Changes an item. Cells are merged: only the keys you send change." { "id:string!" "Item id." "name:string" "New name." "group_id:string" "Move to this group of the same board." "cells:object" "$cells" "version:int" "Version you read; the call fails with a conflict if someone changed the item since." }
    "batch_update_items" "Update many items" Destructive "POST" "/items/batch" "Applies one action to up to 1000 items: update (with patch), move (patch {board_id,group_id}), archive, duplicate or delete." { "ids:strings!" "Item ids." "action:enum(update|delete|archive|move|duplicate)!" "What to do." "patch:object" "For update: {\"name\",\"group_id\",\"cells\"}. For move: {\"board_id\",\"group_id\"}." }
    "move_item" "Move an item to another board" Destructive "POST" "/items/{id}/move" "Moves an item to another board. Values are carried over by matching columns; pass map to choose." { "id:string!" "Item id." "board_id:string!" "Destination board id." "group_id:string!" "Destination group id." "map:object" "Source column key → destination column key." }
    "archive_item" "Archive an item" Destructive "POST" "/items/{id}/archive" "Hides an item from its board without deleting it." { "id:string!" "Item id." }
    "my_work" "My work" Read "GET" "/my-work" "Everything assigned to you across boards, bucketed into overdue, today, this_week, next_week, later and no_date." {}
    // ── collaboration ──
    "list_comments" "List comments" Read "GET" "/updates" "Lists the comment thread on any object." { "object_type:string!" "item, project, deal, company, document, …" "object_id:string!" "Its id." }
    "add_comment" "Add a comment" Write "POST" "/updates" "Posts a comment on any object. People in mentions are notified." { "object_type:string!" "item, project, deal, company, document, …" "object_id:string!" "Its id." "body_text:string!" "The comment, plain text." "parent_id:string" "Comment id to reply to." "mentions:strings" "User ids to notify." }
    "get_activity" "Recent activity" Read "GET" "/events" defaults [("limit", 25)] "Who changed what, newest first, for one object or a whole board." { "object_type:string" "With object_id: history of one object." "object_id:string" "Object id." "board_id:string" "History of one board." "before:int" "Event id to page back from." "limit:int" "25 by default." }
    // ── privacy: admins only ──
    "find_person" "Find what is held about a person" Read "POST" "/privacy/find" "Counts everything the organisation holds about one person, by email address: their own records, links and mentions in text. Admins only." { "email:string!" "The person's email address." }
    "preview_erase" "Preview erasing a person" Read "POST" "/privacy/erase-preview" "Shows what erasing this person would remove, what has to stay and why. Changes nothing. Always call it and show the result before erase_person. Admins only." { "email:string!" "The person's email address." }
    "erase_person" "Erase a person" Destructive "POST" "/privacy/erase" "Erases a person for good: clears their records and replaces their name and address everywhere. It can't be undone. Call preview_erase first and send confirm only after a human has agreed. Admins only." { "email:string!" "The person's email address." "confirm:bool!" "Must be true." }
    "carry_out_privacy_request" "Carry out a privacy request" Destructive "POST" "/privacy/requests/{id}/carry-out" "Does what an open privacy request asks and tells the person: releases their copy, erases, restricts, or stops messages. Needs confirm: true. Admins only." { "id:string!" "Request id, from list_records with resource privacy_requests." "confirm:bool" "Must be true, after a human has agreed." "note:string" "Text for the person. Needed when their data was corrected." }
    "list_notifications" "Notifications" Read "GET" "/notifications" "Your notifications and the unread count." { "unread:bool" "Only unread ones." }
    "mark_notifications_read" "Mark notifications read" Write "POST" "/notifications/read" "Marks notifications as read." { "ids:strings" "Notification ids." "all:bool" "Mark everything read." }
    // ── docs ──
    "create_doc" "Write a doc" Write "POST" "/r/docs" "Creates a document (meeting notes, brief, wiki page)." { "title:string!" "Title." "content_text:string" "Plain text, used for search and previews." "content:object" "Rich body as {\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"…\"}]}]}. Headings: {\"type\":\"heading\",\"attrs\":{\"level\":2},…}. Send the same words in content_text." "workspace_id:string" "Workspace to file it in." "parent_id:string" "Parent doc." "object_type:string" "Attach to an object of this type…" "object_id:string" "…with this id." "visibility:enum(main|private)" "private = only you." }
    "read_doc" "Read a doc" Read "GET" "/r/docs/{id}" "Returns a doc with its rich content and plain text." { "id:string!" "Doc id." }
    // ── time ──
    "start_timer" "Start a timer" Write "POST" "/time/start" "Starts your timer on an item or project. A running timer is stopped and saved first." { "item_id:string" "Item to track." "project_id:string" "Project to track." "work_type_id:string" "Kind of work." "note:string" "What you are doing." }
    "stop_timer" "Stop the timer" Write "POST" "/time/stop" "Stops your running timer and saves the time entry." {}
    "current_timer" "Running timer" Read "GET" "/time/current" "Your running timer, if any." {}
    "log_time" "Log time" Write "POST" "/r/time_entries" "Records time already spent. Defaults to you and today." { "minutes:int!" "Minutes worked, e.g. 90." "date:string" "YYYY-MM-DD." "item_id:string" "Item worked on." "project_id:string" "Project worked on." "work_type_id:string" "Kind of work." "note:string" "What was done." "billable:bool" "Default true." "user_id:string" "Someone else (managers only)." }
    "calendar" "Calendar" Read "GET" "/calendar" "Everything in people's days at once: meetings, connected calendars, bookings, tasks with a time, logged and planned time, time off, holidays, blocked time and deadlines, with expected hours per day. Meetings that aren't on your timesheet carry a `suggestion`. Colleagues' private events read Busy." { "from:string" "First day, YYYY-MM-DD. Default this week." "to:string" "Last day, up to two months later." "user_ids:string" "Ids of people with commas between them. Default you." "team_id:string" "Everybody in this team." "layers:string" "Any of meetings,events,bookings,tasks,time,time_off,holidays,blocks,deadlines,suggestions with commas between them. Default all." }
    "search_calendar" "Search your calendar" Read "GET" "/calendar/search" "Finds your own meetings, connected events, planned and logged time by words, a year either way, the nearest first." { "q:string!" "At least two letters." }
    "find_time" "Find a time for several people" Read "GET" "/calendar/free" "Times when you and the colleagues you name are all at work and free, looking at working hours, holidays, days off, meetings and connected calendars. Says nothing about what fills the rest. Then use create_record with activities to add the meeting." { "user_ids:string" "Ids of the others, with commas between them." "minutes:int" "How long, 30 when left out." "from:string" "First day, YYYY-MM-DD. Today when left out." "to:string" "Last day, two weeks on when left out." }
    "list_booking_links" "Your booking links" Read "GET" "/calendar/booking-links" "Your pages on which clients pick a free time without an account, each with its address, settings and coming bookings." {}
    "create_booking_link" "New booking link" Write "POST" "/calendar/booking-links" "Makes a public page on which anyone with the address can book a free time with you. It shows free times and nothing else. Bookings land in your calendar with the contact and company." { "name:string!" "What the meeting is, as clients read it." "about:string" "A few words for clients." "place:string" "Where it happens or the address of the call. Shown after booking." "minutes:int" "Length, 5 to 480. Default 30." "before_minutes:int" "Kept free before each meeting." "after_minutes:int" "Kept free after each meeting." "notice_minutes:int" "How long ahead somebody has to book. Default 240." "days_ahead:int" "How far ahead somebody can book. Default 30." "hours:object" "E.g. {\"mon\":[[\"09:00\",\"12:00\"]]}. Without it: your working hours." }
    "update_booking_link" "Change a booking link" Write "PATCH" "/calendar/booking-links/{id}" "Changes a booking link, or switches it off and on with `enabled`. Its address stays." { "id:string!" "The link." "enabled:bool" "Off: the page is closed." "name:string" "What clients read." "about:string" "A few words for clients." "place:string" "Shown after booking." "minutes:int" "Length." "before_minutes:int" "Kept free before." "after_minutes:int" "Kept free after." "notice_minutes:int" "Notice." "days_ahead:int" "How far ahead." "hours:object" "As in create_booking_link; {} for your working hours." }
    "delete_booking_link" "Delete a booking link" Destructive "DELETE" "/calendar/booking-links/{id}" "Closes the page for good. Meetings already booked stay." { "id:string!" "The link." }
    "tasks_to_plan" "Your open tasks to plan" Read "GET" "/time/tasks" "Your open tasks with when they are due and whether time is planned for them. Those without planned time come first." {}
    "plan_task" "Plan time for a task" Write "POST" "/time/tasks/{id}/plan" "Puts planned work on a task into your own calendar. It isn't logged until you confirm it." { "id:string!" "Item id." "start:string!" "When it starts, with the offset: 2026-03-02T09:00:00+01:00." "minutes:int" "How long. An hour when left out." "end:string" "When it ends, instead of minutes." "note:string" "What you'll do." }
    "set_task_due" "Change when a task is due" Write "PUT" "/time/tasks/{id}/due" "Moves the date a task is due, in the date column its board uses." { "id:string!" "Item id." "date:string!" "YYYY-MM-DD." }
    "suggest_time" "What to log" Read "GET" "/time/suggestions" "What you did or planned and haven't logged: past meetings, connected calendar events, bookings and planned time, with the project each probably belongs to and why. Nothing is stored until log_suggested_time." { "from:string" "First day, YYYY-MM-DD. Default this week." "to:string" "Last day." }
    "log_suggested_time" "Log the day or week" Write "POST" "/time/log" "Turns suggestions into time entries; nothing is logged twice. Use all=true with from and to for everything that has a project, or entries with an origin from suggest_time plus any changes. An entry without origin logs any stretch of time, split at midnight." { "entries:any" "[{\"origin\":\"…\",\"project_id\":\"…\",\"minutes\":45,\"note\":\"…\"}] or [{\"started_at\":\"…Z\",\"ended_at\":\"…Z\",\"project_id\":\"…\"}]" "all:bool" "Log everything suggested in these days that has a project." "from:string" "First day, YYYY-MM-DD." "to:string" "Last day." }
    "skip_suggested_time" "Don't log this" Write "POST" "/time/skip" "Says that suggestions weren't work, so they aren't suggested again." { "origins:strings!" "Origins from suggest_time." "undo:bool" "Suggest them again." }
    "list_time_rules" "Your rules for meetings" Read "GET" "/time/rules" "Your own rules that say which project a meeting belongs to." {}
    "create_time_rule" "Add a rule for meetings" Write "POST" "/time/rules" "From now on, meetings that match are suggested for this project, or left out." { "name:string" "Name." "match:object!" "{\"words\":[\"stand-up\"],\"people\":[\"client.com\",\"a@b.com\"],\"calendars\":[\"id\"]}: any inside a list, all lists given." "skip:bool" "Never suggest these." "project_id:string" "Project." "item_id:string" "Item." "work_type_id:string" "Kind of work." "billable:bool" "Billable." "note:string" "Note instead of the title." }
    "delete_time_rule" "Remove a rule for meetings" Destructive "DELETE" "/time/rules/{id}" "Removes one of your rules for meetings." { "id:string!" "Rule id." }
    "list_calendars" "Connected calendars" Read "GET" "/calendar/sources" "The calendars you connected, when each was last read and what went wrong." {}
    "connect_calendar" "Connect a calendar" Write "POST" "/calendar/sources" "Connects one of your calendars by its private address in iCal format (webcal or https). Its events appear in your calendar and can become time. The address is kept secret and never shown again." { "address:string!" "The private address." "name:string" "Name. Default the calendar's own." "color:string" "E.g. #2f7de1." "share:enum(busy|details)" "What colleagues see. Default busy; private events always read Busy." "emails:strings" "Your other addresses, to know which invitations you accepted." }
    "update_calendar" "Change a connected calendar" Write "PATCH" "/calendar/sources/{id}" "Renames a connected calendar, changes what colleagues see, or switches it off and on." { "id:string!" "Calendar id." "name:string" "Name." "color:string" "Colour." "share:enum(busy|details)" "What colleagues see." "enabled:bool" "Read and show it." "address:string" "A new private address." "emails:strings" "Your other addresses." }
    "sync_calendar" "Read a calendar now" Write "POST" "/calendar/sources/{id}/sync" "Reads a connected calendar right away instead of within the quarter hour." { "id:string!" "Calendar id." }
    "disconnect_calendar" "Disconnect a calendar" Destructive "DELETE" "/calendar/sources/{id}" "Forgets the calendar's address and its events. Time already logged stays." { "id:string!" "Calendar id." }
    "time_week" "Timesheet" Read "GET" "/time/week" "A person's timesheet for the week or month: rows by project and task, expected hours per day, suggestions, conflicts and the state of the sheet." { "start:string" "Any day in it, YYYY-MM-DD. Default today." "user_id:string" "Someone else (managers only)." }
    "check_timesheet" "Check a timesheet" Read "GET" "/timesheets/check" "What doesn't add up before submitting: overlapping entries, two meetings at once, time on holidays or days off, too long days, missing hours or details. Each issue has a key and the options to settle it." { "start:string" "Any day in the period. Default today." "user_id:string" "Someone else (managers only)." }
    "settle_timesheet" "Settle conflicts" Write "POST" "/timesheets/settle" "Settles issues from check_timesheet. keep_one needs keep (the entry_id or origin that stays), shorten trims the other one around it, split shares the time in half, both_real and accept leave it with a reason for the approver, remove deletes the time of a day off." { "start:string" "Any day in the period." "answers:any!" "[{\"key\":\"…\",\"action\":\"keep_one\",\"keep\":\"…\",\"reason\":\"…\"}]" }
    "submit_timesheet" "Submit a timesheet" Write "POST" "/timesheets/submit" "Hands the period over for approval. Open issues go along with your reason, or stop it (409 with the list) where the rules say so." { "week_start:string!" "Any day in the period, YYYY-MM-DD." "reason:string" "About what is still open." "user_id:string" "Someone else (managers only)." }
    "timesheet_overview" "Who has submitted" Read "GET" "/timesheets/overview" "Everybody's timesheet for one period: expected and logged minutes, state, conflicts, who has to approve and when they were last reminded." { "start:string" "Any day in the period. Default today." "team_id:string" "Only this team." }
    "review_timesheet" "Read a timesheet" Read "GET" "/timesheets/{id}/review" "One submitted timesheet with every entry, conflicts and the person's reasons, for whoever approves it." { "id:string!" "Timesheet id." }
    "approve_timesheets" "Approve timesheets" Write "POST" "/timesheets/approve" "Approves several timesheets, each on its own. Returns which couldn't be approved and why." { "ids:strings!" "Timesheet ids." "note:string" "Note to the people." }
    "reject_timesheet" "Send a timesheet back" Write "POST" "/timesheets/{id}/reject" "Sends a timesheet back to be changed, with remarks on single entries if you like." { "id:string!" "Timesheet id." "note:string" "What to change." "comments:any" "[{\"entry_id\":\"…\",\"note\":\"…\"}]" }
    "remind_timesheets" "Remind people of their time" Write "POST" "/timesheets/nudge" "Reminds people whose timesheet isn't in, at most once an hour each. For reminders that go out by themselves create timesheet_reminders records." { "start:string" "Any day in the period. Default today." "user_ids:strings" "Only these people. Default everybody who is missing." "team_id:string" "Only this team." "message:string" "A line of your own." }
    "time_policy" "Rules for time" Read "GET" "/time/policy" "The rules that hold for somebody's time after organisation, team and project are put together: required fields, rounding, limits, lock, approval, conflicts." { "user_id:string" "Default you." "project_id:string" "Including this project's rules." }
    "set_time_policy" "Set rules for time" Write "PUT" "/time/policy" "Sets the rules of the organisation, or stricter ones for a team or project. Managers only; project managers for their own projects. Replaces what was there." { "team_id:string" "Rules for this team." "project_id:string" "Rules for this project." "settings:object!" "{require:[project|item|work_type|note|times], round_to:15, round_how:nearest|up|down, min_minutes, max_day_minutes, lock_after_days, approver:none|manager|project_manager|both, conflicts:off|warn|block, gaps:off|warn|block, and for the organisation only period:week|month, views:[grid|calendar|list], basis:available|contracted, overtime:week|day, realization:invoiced|all}" }
    "time_figures" "Figures about time" Read "GET" "/time/figures" "Capacity, utilisation, billable share, booked against logged, overtime, value, realisation, effective rate and margin, each with its definition, the sum behind it and where others count differently." { "from:string" "First day, YYYY-MM-DD. Default this week." "to:string" "Last day." "user_id:string" "One person." "team_id:string" "A team." "project_id:string" "A project." "everyone:bool" "The whole organisation." "basis:enum(available|contracted)" "Share of available hours, or of agreed hours." }
    "holiday_calendars" "Holiday calendars" Read "GET" "/holiday-calendars" "The holiday calendars in use, who has which and the next holiday of each." {}
    "add_holiday_calendar" "Add a country's holidays" Write "POST" "/holiday-calendars/from-country" "Adds the public holidays of a country or region, kept up to date each year. They take the day out of people's expected hours." { "country:string!" "Two letters, e.g. DE." "region:string" "Code of the region, e.g. BY. GET /holiday-calendars/available lists them." "name:string" "Name." "is_default:bool" "For everybody who has no other." }
    "import_holidays" "Import holidays" Write "POST" "/holiday-calendars/import" "Adds holidays from the text of a calendar file or from lines like 2026-12-24, Christmas Eve, half." { "content:string!" "The text." "name:string" "Name of a new calendar." "calendar_id:string" "Add to this one instead." "is_default:bool" "For everybody who has no other." }
    "assign_holiday_calendar" "Choose who has these holidays" Write "PUT" "/holiday-calendars/{id}/people" "Sets who has this holiday calendar. Replaces what was there." { "id:string!" "Calendar id." "everyone:bool" "Everybody who has no other." "user_ids:strings" "People." "team_ids:strings" "Teams." }
    "get_planner" "Team capacity" Read "GET" "/planner" "Capacity, bookings, tasks and time off per person per day. Use it to answer who is free or overbooked." { "from:string!" "First day, YYYY-MM-DD." "to:string!" "Last day, YYYY-MM-DD." }
    // ── sales documents & money ──
    "get_document" "Get a quote, invoice or bill" Read "GET" "/documents/{id}/full" "A financial document with its lines, payments, company, project and the documents it came from or became. List documents with list_records resource=documents and a filter on kind and status." { "id:string!" "Document id." }
    "set_document_lines" "Replace document lines" Destructive "PUT" "/documents/{id}/lines" body "lines" "Replaces all lines of a draft document and recalculates totals. Create the document first with create_record resource=documents and {\"kind\":\"quote\",\"company_id\"}." { "id:string!" "Document id." "lines:objects!" "[{\"name\",\"quantity\",\"unit\",\"unit_price\",\"unit_cost\",\"discount_pct\",\"tax_rate\",\"section\",\"description\",\"product_id\"}]. Percentages are whole numbers: 20 = 20%." }
    "send_document" "Send a document" Destructive "POST" "/documents/{id}/send" "Emails the document to its contact and marks it sent. This contacts someone outside the organisation: confirm with the user first." { "id:string!" "Document id." "confirm:bool!" "true once the user has agreed to this in the conversation." }
    "convert_document" "Convert a document" Write "POST" "/documents/{id}/convert" "Creates the next document from this one, e.g. quote → order or invoice, keeping the lineage." { "id:string!" "Source document id." "to:enum(quote|order|contract|invoice|prepayment_invoice|credit_note|purchase_order|bill)!" "Kind to create." "line_ids:strings" "Only these lines." "percent:number" "Only this share, e.g. 50 for a deposit." }
    "record_payment" "Record a payment" Write "POST" "/documents/{id}/payments" "Records money received for an invoice or paid on a bill. The balance and status follow." { "id:string!" "Document id." "amount:number!" "Amount in the document's currency." "date:string" "YYYY-MM-DD, today by default." "method:enum(bank|card|cash|online|credit|other)" "How it was paid." "reference:string" "Bank reference." }
    "invoice_from_work" "Invoice tracked work" Write "POST" "/invoices/from-work" "Drafts an invoice from a project's uninvoiced billable time and, optionally, expenses." { "project_id:string!" "Project id." "from:string!" "First day, YYYY-MM-DD." "to:string!" "Last day, YYYY-MM-DD." "group_by:enum(person|work_type|item|none)" "One line per…" "include_expenses:bool" "Add billable expenses." }
    "get_project_financials" "Project financials" Read "GET" "/projects/{id}/financials" "Budget, quoted, hours, labour cost, expenses, invoiced, paid, work in progress and margin for one project, with breakdown by phase and person." { "id:string!" "Project id." }
    // ── agreements ──
    "get_context" "Everything about one record" Read "GET" "/context/{type}/{id}" "The record with everything connected to it that you may see: linked records, agreements, open work, money, people, recent activity, and the actions possible next with why_not when one is blocked. Start here when asked about a company, deal, project, quote or agreement." { "type:string!" "Object type, e.g. company, deal, project, document, agreement." "id:string!" "Object id." }
    "agreement_summary" "Agreements at a glance" Read "GET" "/agreements/summary" "Counts by status, what waits for you, what waits for others, what expires soon and the median time to sign. List agreements with list_records resource=agreements." {}
    "get_agreement" "Get an agreement" Read "GET" "/agreements/{id}/full" "An agreement with recipients, fields, linked quote, approvals, versions, views and evidence, and what you may do with it." { "id:string!" "Agreement id." }
    "create_agreement" "Draft an agreement" Write "POST" "/agreements/from-template" "Drafts an agreement from a template without sending it. List templates with list_records resource=agreement_templates; their roles say who is needed." { "template_id:string!" "Template id." "title:string" "Title; the template's name by default." "recipients:objects" "[{\"role_key\",\"name\",\"email\"}] for the template's roles." "values:object" "Values for the {{custom.…}} names in the text." "company_id:string" "Company it is with." "contact_id:string" "Contact person." "deal_id:string" "Deal it belongs to." "project_id:string" "Project it belongs to." "document_id:string" "Quote whose prices it shows." }
    "agreement_from_quote" "Draft a proposal from a quote" Write "POST" "/agreements/from-document/{document_id}" "Drafts a proposal around a quote, order or contract. When everyone signs it, the document is accepted." { "document_id:string!" "Document id." }
    "check_agreement" "Check before sending" Read "GET" "/agreements/{id}/check" "What is missing before an agreement can go out, and notes on whether electronic signing suits this kind of document in the places involved. The notes are general information with their sources, not legal advice; places that weren't checked are named." { "id:string!" "Agreement id." }
    "send_agreement" "Send an agreement for signature" Destructive "POST" "/agreements/{id}/send" "Freezes the agreement and mails it to the people who sign first. This contacts people outside the organisation: show the user who gets it, and send only after they agreed." { "id:string!" "Agreement id." "message:string" "Personal note in the mail." "confirm:bool!" "true once the user has agreed to this in the conversation." }
    "remind_agreement" "Remind signers" Write "POST" "/agreements/{id}/remind" "Mails a reminder to those whose turn it is. This contacts people outside the organisation: ask the user first." { "id:string!" "Agreement id." "recipient_id:string" "Only this person." "confirm:bool!" "true once the user has agreed to this in the conversation." }
    "void_agreement" "Stop an agreement" Destructive "POST" "/agreements/{id}/void" "Withdraws an agreement that is out for signature: all links stop working and a linked quote can be edited again. Can't be undone, only revised and sent again." { "id:string!" "Agreement id." "reason:string!" "Why, for the record." "confirm:bool!" "true once the user has agreed to this in the conversation." }
    "bulk_send_agreements" "Send a template to many" Destructive "POST" "/agreement-templates/{id}/bulk-send" "Creates and sends one agreement per row, up to 500. Each row succeeds or fails on its own. Try dry_run first and show the user the list; sending needs their agreement." { "id:string!" "Template id." "rows:objects!" "[{\"recipients\":[{\"role_key\",\"name\",\"email\"}],\"values\":{}}]" "dry_run:bool" "Only check the rows." "request_id:string" "A UUID you choose for this sending. Use the same one when repeating it, so nobody gets a second copy." "confirm:bool" "true once the user has agreed to this in the conversation. Not needed with dry_run." }
    "verify_agreement" "Check the evidence" Read "GET" "/agreements/{id}/verify" "Checks whether anything was changed since signing: the evidence chain, what was sent and the seal on the signed file." { "id:string!" "Agreement id." }
    // ── insight ──
    "run_report" "Run a report" Read "GET" "/reports/{name}" "Runs a prebuilt business report. Returns columns, rows and totals." { "name:enum(utilization|billable|profitability|wip|revenue-forecast|revenue-recognition|receivables-aging|cash-flow|sales-pipeline|sales-performance|quoted-vs-actual|supplier-costs|time|team-performance|targets|detailed-financial)!" "Report." "from:string" "First day, YYYY-MM-DD." "to:string" "Last day, YYYY-MM-DD." "group_by:string" "Dimension, e.g. user, project, company, month." "project_id:string" "Only this project." "company_id:string" "Only this company." "user_id:string" "Only this person." "basis:enum(available|contracted)" "For utilisation: share of available hours, or of agreed hours." }
    "query_data" "Aggregate data" Read "POST" "/query" "Answers how many / how much questions over a board or record type: one measure, optional grouping and filter. E.g. {\"source\":\"deals\",\"measure\":{\"agg\":\"sum\",\"field\":\"value\"},\"group_by\":[{\"field\":\"stage_id\"}]}. Prefer it to listing rows and adding them up." { "source:string!" "Resource key, or board:<board id>." "measure:object!" "{\"agg\":\"count|sum|avg|min|max|median|count_distinct\",\"field\":\"…\"}; field is not needed for count." "group_by:objects" "[{\"field\":\"…\",\"bucket\":\"day|week|month|quarter|year\"}]; bucket is for dates." "filter:object" "$filter" "sort:any" "Order of the rows." "limit:int" "Rows to return." }
    "metric_value" "Value of a defined metric" Read "GET" "/metrics/{key}/value" "Computes a metric the organisation has defined, so your number matches everyone else's. List them with list_records resource=metrics; prefer certified ones." { "key:string!" "Metric key." "group_by:string" "One of the metric's dimensions." "from:string" "First day, YYYY-MM-DD." "to:string" "Last day, YYYY-MM-DD." }
    "get_ontology" "Business ontology" Read "GET" "/ontology" "The organisation's vocabulary: object types with synonyms and descriptions, and how they link (project belongs to company, item blocks item, …). Read it when the user's words don't match record type names." {}
    "traverse_graph" "Explore connections" Read "GET" "/graph/{type}/{id}" "Walks the links around one object: a company's deals, projects, invoices, people. Returns nodes and edges." { "type:string!" "Object type, e.g. company, item, project." "id:string!" "Object id." "depth:int" "1 to 3 hops, 1 by default." }
    "link_records" "Link two objects" Write "POST" "/r/links" "Creates a typed link between any two objects. Link types are in get_ontology." { "type_key:string!" "Link type key." "from_type:string!" "Type of the source object." "from_id:string!" "Its id." "to_type:string!" "Type of the target object." "to_id:string!" "Its id." }
    // ── access ──
    "security_overview" "Check the organisation's security" Read "GET" "/org/security" "The security settings, a checklist of what could be tighter (two-factor, single sign-on, domains, tokens that never expire, public links, guests) and the numbers behind it. Admins only. Changing them takes an owner in the web app." {}
    "list_security_log" "Read the security log" Read "GET" "/org/audit-log" defaults [("limit", 50)] "Who signed in or failed to, and who changed access, tokens, links, single sign-on or exported data, newest first. Admins only." { "action:string" "E.g. signed_in, sign_in_failed, created, updated, deleted, exported, shared." "object_type:string" "E.g. session, member, api_token, domain, sso_connection." "actor_id:string" "Id of the person who did it." "ok:bool" "false: only what failed or was refused." "from:string" "RFC 3339 time." "to:string" "RFC 3339 time." "q:string" "Part of a name or address, or a whole IP address." "before:int" "The last id you have, for older entries." "limit:int" "Up to 500." }
    "sign_out_member" "Sign a member out everywhere" Destructive "POST" "/org/members/{user_id}/sign-out" "Ends all of a member's sessions in this organisation, for a lost device or a suspicion. They can sign in again. Admins only." { "user_id:string!" "Member id from list_people." }
    "list_access_bundles" "List access bundles" Read "GET" "/org/bundles" "The named sets of rights this organisation gives people, and who holds each. Admins only." {}
    "create_access_bundle" "Create an access bundle" Write "POST" "/org/bundles" "A named set of rights to hand to people or teams. Admins only." { "name:string!" "E.g. Consultant." "description:string" "Who it is for." "grants:strings!" "Module rights such as \"projects:write\", \"crm:read\"." "reach:enum(all|team|assigned)" "Which clients and projects they see." "company_ids:strings" "Clients they always see." "project_ids:strings" "Projects they always see." }
    "set_member_bundles" "Give someone access bundles" Destructive "PUT" "/org/members/{user_id}/bundles" "Replaces the bundles a member holds themselves. Admins only." { "user_id:string!" "Member id." "bundle_ids:strings!" "Every bundle they should hold." }
    "invite_board_guest" "Invite someone from outside to a board" Destructive "POST" "/boards/{board_id}/guests" "Mails an invitation that opens this board: only what the person is on, or all of it. Board owners." { "board_id:string!" "Board id." "email:string!" "Their address." "access:string" "editor (default) or viewer." "scope:string" "assigned (default): only items they are on, made or were tagged in. all: the whole board." "item_ids:strings" "Items to show them right away." }
    "ask_for_access" "Ask for access" Write "POST" "/access-requests" "Asks whoever runs a board, item or project to let you in. Always answers the same, whether or not it exists." { "object_type:string!" "board, item or project." "object_id:string!" "Its id, as in the link you were given." "note:string" "Why you need it." }
    "list_access_requests" "List requests for access" Read "GET" "/access-requests" "People waiting for your answer." { "status:string" "open, granted or declined." }
    "answer_access_request" "Answer a request for access" Destructive "POST" "/access-requests/{id}/decide" "Lets someone in, or doesn't." { "id:string!" "Request id." "grant:bool!" "true lets them in." "access:string" "editor (default) or viewer." "scope:string" "For people from outside: assigned or all." }
    "get_open_work" "See what someone still has open" Read "GET" "/org/members/{user_id}/open-work" "Counts of a member's unfinished items, projects, clients, deals and more: what a colleague would take over. Admins only." { "user_id:string!" "Member id." }
    "hand_over_work" "Hand someone's work to a colleague" Destructive "POST" "/org/members/{user_id}/hand-over" "Puts a colleague in a member's place on everything unfinished. Finished work, logged time and sent documents keep the old name. Admins only." { "user_id:string!" "Whose work." "to:string!" "Member id of the colleague." "kinds:strings" "Only these, as named by get_open_work. Everything if left out." }
    "get_member_access" "See what someone can access" Read "GET" "/org/members/{user_id}/access" "A member's rights and how much they can see, with examples. Admins only." { "user_id:string!" "Member id." }
    "share_project" "Share a project with its client" Destructive "PUT" "/projects/{id}/portal" "Chooses what the client's people see of a project in their portal. Replaces the current choice; an empty list shows only its name and dates." { "id:string!" "Project id." "shares:strings!" "Any of tasks, messages, budget, time." }
    "invite_client" "Invite a client to the portal" Write "POST" "/companies/{id}/portal/people" "Emails someone at a client a login that shows only what is shared with that client." { "id:string!" "Company id." "email:string!" "Their email address." "finance:bool" "May see quotes and invoices sent to them." "decide:bool" "May accept or decline quotes." "project_ids:strings" "Only these projects; leave out for every shared one." }
    // ── automation & import ──
    "automation_catalog" "What automations can do" Read "GET" "/automations/catalog" "Trigger and action types with their fields, plus ready-made recipes. Read it before create_automation." {}
    "create_automation" "Create an automation" Write "POST" "/automations" "Creates a rule: when trigger, if conditions, then actions in order. E.g. trigger {\"type\":\"status_changed\",\"column\":\"status\",\"to\":\"done\"}, actions [{\"type\":\"notify\",\"to\":\"…\",\"message\":\"{item.name} is done\"}]." { "name:string!" "Short name." "board_id:string" "Board it runs on; leave out for record triggers." "trigger:object!" "{\"type\",…} from automation_catalog." "conditions:object" "$filter" "actions:objects!" "[{\"type\",…}] in order. Text may use {item.name}, {column.key}, {user.name}, {today}." "enabled:bool" "Default true." }
    "list_workflows" "List automations and workflows" Read "GET" "/automations" "Automations and workflows the caller may change, with what starts them, whether they are on, and their last error." { "board_id:string" "Only this board's." }
    "create_workflow" "Draft a workflow" Write "POST" "/automations" "Makes a workflow with waits, branches, repeats and approvals as a draft: nothing runs until publish_workflow. Start from a template or give a draft. E.g. draft {\"triggers\":[{\"type\":\"record_changed\",\"resource\":\"deals\",\"field\":\"stage_id\"}],\"flow\":[{\"id\":\"w\",\"type\":\"wait\",\"mode\":\"time\",\"amount\":3,\"unit\":\"days\"},{\"id\":\"n\",\"type\":\"notify\",\"to\":[\"assignees\"],\"message\":\"{record.name}\"}]}." { "name:string!" "Short name." "kind:enum(workflow)!" "Always workflow." "board_id:string" "Board it runs on; leave out for record triggers." "folder:string" "Folder to file it under." "template:string" "Key of a template from automation_catalog." "draft:object" "{triggers,conditions,flow,settings}. Step types are in automation_catalog under actions and flow." }
    "update_workflow_draft" "Change a workflow's draft" Write "PATCH" "/automations/{id}" "Replaces the draft of a workflow. What is published keeps running until you publish." { "id:string!" "Workflow id." "draft:object!" "The whole draft: {triggers,conditions,flow,settings}." }
    "validate_workflow" "Check a workflow" Write "POST" "/automations/{id}/validate" "Lists everything that is wrong or missing in the draft, with the step it belongs to. Changes nothing." { "id:string!" "Workflow id." }
    "test_workflow" "Try a workflow" Write "POST" "/automations/{id}/test" "Goes through the draft with a real item or record and undoes everything: nobody is told, nothing is kept. Shows the path taken and why." { "id:string!" "Workflow id." "item_id:string" "Item to try it on, for board workflows." "record_id:string" "Record to try it on." "payload:any" "What a webhook would have sent." "assume:object" "{\"<step id>\":\"approved|declined|timeout\"} for approvals and waits." }
    "publish_workflow" "Publish a workflow" Destructive "POST" "/automations/{id}/publish" "Makes the draft the live version and switches it on. From then on it acts by itself, which can include emailing people: show the user what it does and ask first." { "id:string!" "Workflow id." "note:string" "What changed, for the version history." "confirm:bool!" "true once the user has agreed to this in the conversation." }
    "list_workflow_runs" "List runs" Read "GET" "/automation-runs" "What automations and workflows did or are waiting for, newest first, with the number of each status in the last 30 days." { "automation_id:string" "Only this one." "status:string" "Comma-separated: running, waiting, ok, failed, stopped, cancelled, skipped." "object_id:string" "Only runs about this item or record." "limit:int" "1 to 200." "before:int" "next_before of the previous page." }
    "get_workflow_run" "Look into a run" Read "GET" "/automation-runs/{id}" "One run step by step: what it did, what it was given, what it waits for, or why it failed." { "id:string!" "Run id." }
    "list_my_approvals" "List approvals" Read "GET" "/workflow-approvals" "Decisions that workflows are waiting for the user to make." { "status:enum(pending|decided)" "pending or decided." }
    "decide_approval" "Answer an approval" Destructive "POST" "/workflow-approvals/{id}/decide" "Approves or declines in the user's name, and the workflow goes on. Only do this when the user has said which it is." { "id:string!" "Approval id." "decision:enum(approved|declined)!" "The user's answer." "note:string" "Their reason." "confirm:bool!" "true once the user has decided this in the conversation." }
    "create_alert" "Create an alert" Write "POST" "/alerts" "Tells someone when a field changes, a number crosses a line, or on a schedule. E.g. kind threshold, settings {\"measure\":{\"type\":\"project_budget\"},\"op\":\"above\",\"value\":80}. Each reader hears only what they may see." { "name:string!" "Short name." "kind:enum(change|threshold|summary)!" "What it watches." "settings:object!" "change: {board_id|resource,field,to,conditions}; threshold: {measure,op,value,recover}; summary: {every:{unit,weekday,at},metrics:[key],lists:[{board_id|resource,conditions}]}." "channels:object" "{\"inbox\":true,\"email\":false}" "shared:bool" "For others as well; managers only." "recipients:objects" "[{\"kind\":\"user|team|role\",\"id\":\"…\"}] when shared." }
    "list_alerts" "List alerts" Read "GET" "/alerts" "The user's own alerts and the shared ones they receive or manage." {}
    "check_duplicates" "Check for duplicates" Read "POST" "/duplicates/check" "Existing records like the one you are about to create, with how sure it is and why. Call it before create_record for companies, contacts, products, deals and projects, and use the existing record if it is the same." { "resource:enum(companies|contacts|products|deals|projects)!" "Record type." "data:object!" "The field values you would create it with." "id:string" "Leave this record out of the answer." }
    "list_duplicates" "List duplicates" Read "GET" "/duplicates" "Pairs of records that look like the same one, surest first, with the reasons." { "resource:enum(companies|contacts|products|deals|projects)" "Only this type." "level:enum(certain|likely|possible)" "Only this level." "status:enum(open|dismissed)" "Open by default." "id:string" "Only pairs with this record." "limit:int" "Up to 200." "offset:int" "Skip this many." }
    "preview_merge" "Preview a merge" Read "POST" "/duplicates/merge-preview" "What merging two records would do: the resulting fields, what moves, and what stands in the way. Changes nothing." { "resource:enum(companies|contacts|products|deals|projects)!" "Record type." "keep:string!" "Id of the record that stays." "remove:string!" "Id of the one that goes into it." "values:object" "Field values to set instead of the suggested ones." }
    "merge_records" "Merge two records" Destructive "POST" "/duplicates/merge" "Moves everything from one record to another and puts the first in the trash. Its id keeps leading to the kept one. Can be undone for 30 days. Show the user preview_merge first." { "resource:enum(companies|contacts|products|deals|projects)!" "Record type." "keep:string!" "Id of the record that stays." "remove:string!" "Id of the one that goes into it." "values:object" "Field values to set instead of the suggested ones." }
    "undo_merge" "Undo a merge" Destructive "POST" "/duplicates/merges/{id}/undo" "Brings the merged record back with what was moved from it." { "id:string!" "merge_id from merge_records or list_merges." }
    "list_merges" "List merges" Read "GET" "/duplicates/merges" "Merged records, newest first, and whether each can still be undone." { "resource:enum(companies|contacts|products|deals|projects)" "Only this type." "id:string" "Only merges with this record." "limit:int" "Up to 200." }
    "dismiss_duplicate" "Mark as not duplicates" Write "POST" "/duplicates/{id}/dismiss" "Two records are different; don't report the pair again." { "id:string!" "Id of the pair from list_duplicates." }
    "reopen_duplicate" "Report a pair again" Write "POST" "/duplicates/{id}/reopen" "Takes back dismiss_duplicate." { "id:string!" "Id of the pair." }
    "scan_duplicates" "Look for duplicates now" Write "POST" "/duplicates/scan" "Compares records changed since the last scan. It also runs every day." {}
    "import_bundle" "Import records from another system" Destructive "POST" "/import/bundle" "Creates or updates many records of mixed types in one call, matched by your own ids, so sending the same bundle twice changes nothing. References between records use those ids in any order. Use dry_run to check first." { "source:string!" "Name of the system the ids come from; keep it the same every time." "records:objects!" "[{\"type\":\"company\",\"external_id\":\"C1\",\"data\":{\"name\":\"Acme\"}},{\"type\":\"contact\",\"external_id\":\"P1\",\"data\":{\"first_name\":\"Ann\"},\"refs\":{\"company_id\":{\"type\":\"company\",\"external_id\":\"C1\"}}}]. Also board, group, column, item (cells by column name, labels instead of option ids) and comment." "existing:enum(update|skip|create|ask)" "What to do with companies, contacts, products, deals and projects that are already here under another id. Default update; ask leaves them out and lists them in `unsure`. Settle one with \"match\":\"create\", \"skip\" or a record id on that record." "dry_run:bool" "Validate and report without saving." }
};
    for x in &mut t { for p in &mut x.params { p.help = match p.help { "$resource" => RESOURCE, "$filter" => FILTER, "$cells" => CELLS, o => o }; } }
    t
});

pub fn get(name: &str) -> Option<&'static Tool> { TOOLS.iter().find(|t| t.name == name) }

impl Tool {
    /// JSON Schema (2020-12) of the arguments.
    pub fn input_schema(&self) -> Value {
        let props: Map<String, Value> = self.params.iter().map(|p| {
            let mut v = match &p.ty {
                Ty::String => json!({"type": "string"}), Ty::Int => json!({"type": "integer"}), Ty::Number => json!({"type": "number"}), Ty::Bool => json!({"type": "boolean"}),
                Ty::Object => json!({"type": "object"}), Ty::Any => json!({}), Ty::Strings => json!({"type": "array", "items": {"type": "string"}}), Ty::Objects => json!({"type": "array", "items": {"type": "object"}}),
                Ty::Enum(o) => json!({"type": "string", "enum": o}),
            };
            v["description"] = p.help.into(); (p.name.to_string(), v)
        }).collect();
        json!({"type": "object", "properties": props, "required": self.params.iter().filter(|p| p.required).map(|p| p.name).collect::<Vec<_>>(), "additionalProperties": false})
    }

    /// Reaches people outside the organisation or erases someone, so it has to be confirmed.
    pub fn confirms(&self) -> bool { self.params.iter().any(|p| p.name == "confirm") }
    /// Checks the arguments and builds the HTTP call. Errors are written for the model that made the mistake.
    pub fn call(&self, args: &Value) -> Result<Call, String> {
        let empty = Map::new();
        let args = match args { Value::Null => &empty, Value::Object(m) => m, _ => return Err("Arguments must be a JSON object".into()) };
        if let Some(k) = args.keys().find(|k| !self.params.iter().any(|p| p.name == *k)) {
            return Err(format!("Unknown argument `{k}`. {} takes: {}", self.name, if self.params.is_empty() { "no arguments".into() } else { self.params.iter().map(|p| p.name).collect::<Vec<_>>().join(", ") }));
        }
        let mut rest = Map::new();
        for p in &self.params {
            let v = args.get(p.name).filter(|v| !v.is_null());
            let Some(v) = v else { if p.required { return Err(format!("Missing argument `{}`: {}", p.name, p.help)); } continue };
            let ok = match &p.ty {
                Ty::String => v.is_string(), Ty::Int => v.is_i64() || v.is_u64(), Ty::Number => v.is_number(), Ty::Bool => v.is_boolean(), Ty::Object => v.is_object(), Ty::Any => true,
                Ty::Strings => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)), Ty::Objects => v.as_array().is_some_and(|a| a.iter().all(Value::is_object)),
                Ty::Enum(o) => v.as_str().is_some_and(|s| o.contains(&s)),
            };
            if !ok { return Err(format!("`{}` has the wrong type. {}{}", p.name, if let Ty::Enum(o) = &p.ty { format!("Use one of {}. ", o.join(", ")) } else { String::new() }, p.help)); }
            rest.insert(p.name.into(), v.clone());
        }
        let private = self.confirms() && self.path.starts_with("/privacy/");
        // Reaching people outside needs a person's yes; a dry run reaches nobody.
        if self.confirms() && rest.shift_remove("confirm") != Some(Value::Bool(true)) && rest.get("dry_run") != Some(&Value::Bool(true)) { return Err(format!("{} {}. Tell the user exactly what will happen, and call it again with confirm: true once they agree.", self.title, if private { "changes or removes someone's data" } else { "acts outside the organisation" })); }
        // These handlers ask for it themselves, whoever calls them.
        if private { rest.insert("confirm".into(), true.into()); }
        for (k, v) in self.defaults { rest.entry(*k).or_insert_with(|| (*v).into()); }
        let mut path = String::new();
        for (i, seg) in self.path.split('/').enumerate() {
            if i > 0 { path.push('/'); }
            match seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                Some(name) => {
                    let v = rest.shift_remove(name).unwrap_or_default(); let s = v.as_str().unwrap_or_default();
                    // Dot segments would be normalised into a different route.
                    if s.is_empty() || s == "." || s == ".." { return Err(format!("`{name}` can't be `{s}`")); }
                    path.push_str(&encode(s));
                }
                None => path.push_str(seg),
            }
        }
        if matches!(self.method, "GET" | "DELETE") {
            let q: Vec<String> = rest.iter().map(|(k, v)| format!("{k}={}", encode(&v.as_str().map(String::from).unwrap_or_else(|| v.to_string())))).collect();
            if !q.is_empty() { path = format!("{path}?{}", q.join("&")); }
            return Ok(Call { method: self.method, path, body: None });
        }
        let body = match self.body { Body::Rest => Value::Object(rest), Body::Arg(a) => rest.shift_remove(a).unwrap_or_default() };
        Ok(Call { method: self.method, path, body: Some(body) })
    }
}

/// Percent-encodes everything but unreserved characters.
pub fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sending_needs_a_yes() {
        for n in ["send_document", "send_agreement", "remind_agreement"] {
            let t = get(n).unwrap();
            for a in [json!({"id": "x"}), json!({"id": "x", "confirm": false}), json!({"id": "x", "confirm": "true"})] { assert!(t.call(&a).is_err(), "{n} {a}"); }
            assert!(t.call(&json!({"id": "x", "confirm": true})).unwrap().body.unwrap().get("confirm").is_none());
        }
        let b = get("bulk_send_agreements").unwrap(); assert!(b.call(&json!({"id": "x", "rows": []})).is_err()); assert!(b.call(&json!({"id": "x", "rows": [], "dry_run": true})).is_ok());
    }
    #[test]
    fn every_tool_is_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for t in TOOLS.iter() {
            assert!(seen.insert(t.name), "duplicate {}", t.name); assert!(t.description.len() > 25, "{}", t.name);
            for seg in t.path.split('/').filter_map(|s| s.strip_prefix('{')) { let n = seg.trim_end_matches('}'); assert!(t.params.iter().any(|p| p.name == n && p.required), "{} path {n}", t.name); }
            if let Body::Arg(a) = t.body { assert!(t.params.iter().any(|p| p.name == a && p.required), "{} body {a}", t.name); }
            assert_eq!(t.effect == Effect::Read, t.method == "GET" || matches!(t.name, "query_items" | "query_data" | "find_person" | "preview_erase" | "check_duplicates" | "preview_merge"), "{}", t.name);
            assert!(t.params.iter().all(|p| !p.help.starts_with('$')), "{}", t.name);
        }
        assert!(TOOLS.len() >= 45);
    }
    #[test]
    fn arguments_become_requests() {
        let c = get("list_records").unwrap().call(&json!({"resource": "companies", "filter": {"field": "name", "op": "eq", "value": "A&B"}})).unwrap();
        assert_eq!((c.method, c.path.as_str(), c.body), ("GET", "/r/companies?filter=%7B%22field%22%3A%22name%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22A%26B%22%7D&limit=25", None));
        let c = get("update_record").unwrap().call(&json!({"resource": "companies", "id": "1", "data": {"name": "B"}})).unwrap();
        assert_eq!(c, Call { method: "PATCH", path: "/r/companies/1".into(), body: Some(json!({"name": "B"})) });
        let c = get("get_record").unwrap().call(&json!({"resource": "a/../b", "id": "x?y"})).unwrap(); assert_eq!(c.path, "/r/a%2F..%2Fb/x%3Fy");
        assert!(get("get_record").unwrap().call(&json!({"resource": "..", "id": "x"})).is_err());
        for bad in [json!({"resource": "x"}), json!({"resource": "x", "id": 5}), json!({"resource": "x", "id": "1", "nope": 1}), json!([1])] { assert!(get("get_record").unwrap().call(&bad).is_err(), "{bad}"); }
    }
}
