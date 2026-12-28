//! What automations are made of. One table drives the editor's forms, validation on save, and the documentation.
use serde_json::{Value, json};
use std::sync::LazyLock;

/// One setting of a trigger or action. `ty` decides both the editor control and how the value is checked.
pub struct F { pub name: &'static str, pub ty: &'static str, pub label: &'static str, pub required: bool, /** enum choices, or accepted column types */ pub of: &'static [&'static str], pub help: &'static str }
pub struct Spec { pub ty: &'static str, pub label: &'static str, pub about: &'static str, pub group: &'static str, /** board | global | any */ pub scope: &'static str, /** acts on an item */ pub item: bool, pub fields: Vec<F> }

fn f(name: &'static str, ty: &'static str, label: &'static str) -> F { F { name, ty, label, required: false, of: &[], help: "" } }
impl F {
    fn req(mut self) -> F { self.required = true; self }
    fn of(mut self, of: &'static [&'static str]) -> F { self.of = of; self }
    fn help(mut self, h: &'static str) -> F { self.help = h; self }
    fn json(&self) -> Value {
        // The editor needs fewer distinctions than validation does.
        let control = match self.ty { "cells" | "subcells" => "fields", "json" => "long", "value" => "text", t => t };
        let mut v = json!({"name": self.name, "type": control, "label": self.label, "required": self.required});
        if self.ty == "enum" { v["options"] = self.of.iter().map(|o| json!({"value": o, "label": o.replace('_', " ")})).collect(); }
        if self.ty == "column" && !self.of.is_empty() { v["column_types"] = json!(self.of); }
        if self.ty == "field" && !self.of.is_empty() { v["field_kind"] = self.of[0].into(); }
        if self.ty == "value" { v["value_of"] = "column".into(); }
        if !self.help.is_empty() { v["help"] = self.help.into(); }
        v
    }
}
impl Spec {
    fn json(&self) -> Value { json!({"type": self.ty, "label": self.label, "description": self.about, "group": self.group, "scope": self.scope, "fields": self.fields.iter().map(F::json).collect::<Vec<_>>()}) }
}
fn on(ty: &'static str, label: &'static str, about: &'static str, group: &'static str, scope: &'static str, fields: Vec<F>) -> Spec { Spec { ty, label, about, group, scope, item: scope == "board", fields } }
/// An action on an item; each can be pointed at the item just created, or the parent, instead of the triggering item.
fn act(ty: &'static str, label: &'static str, about: &'static str, group: &'static str, mut fields: Vec<F>) -> Spec {
    fields.push(f("target", "enum", "Apply to").of(&["item", "created", "parent", "each"]).help("The item that triggered this, the one an earlier step created, the parent item, or the one a repeat is at"));
    Spec { ty, label, about, group, scope: "any", item: true, fields }
}
fn act_free(ty: &'static str, label: &'static str, about: &'static str, group: &'static str, fields: Vec<F>) -> Spec { Spec { ty, label, about, group, scope: "any", item: false, fields } }

const DATES: &[&str] = &["date", "timeline"];
pub static TRIGGERS: LazyLock<Vec<Spec>> = LazyLock::new(|| vec![
    on("item_created", "Item is created", "When someone adds an item to the board", "Items", "board", vec![]),
    on("item_updated", "Item is changed", "When anything on an item changes", "Items", "board", vec![]),
    on("name_changed", "Name changes", "When an item is renamed", "Items", "board", vec![]),
    on("item_moved", "Item changes group", "When an item moves to a group", "Items", "board", vec![f("group_id", "group", "To group").help("Leave empty for any group")]),
    on("column_changed", "Column changes", "When a column gets a new value", "Columns", "board", vec![f("column", "column", "Column").req(), f("from", "value", "From"), f("to", "value", "To")]),
    on("status_changed", "Status changes", "When a status changes to something", "Columns", "board", vec![f("column", "column", "Status column").of(&["status", "dropdown"]), f("from", "status_value", "From"), f("to", "status_value", "To")]),
    on("person_assigned", "Person is assigned", "When someone is added to a people column", "Columns", "board", vec![f("column", "column", "People column").of(&["people"]), f("user_id", "user", "Person")]),
    on("button_clicked", "Button is clicked", "When someone clicks a button column", "Columns", "board", vec![f("column", "column", "Button").of(&["button"]).req()]),
    on("subitem_created", "Subitem is created", "When someone adds a subitem", "Subitems", "board", vec![]),
    on("all_subitems_done", "All subitems are done", "When the last open subitem is finished; acts on the parent", "Subitems", "board", vec![]),
    on("dependency_done", "Dependencies are done", "When everything an item was waiting for is finished; acts on the waiting item", "Dependencies", "board", vec![]),
    on("date_arrives", "Date arrives", "On, before or after a date in a column", "Dates", "board", vec![f("column", "column", "Date column").of(DATES).req(), f("offset_days", "number", "Days after").help("0 is the day itself, -3 is three days before"), f("at", "time", "At"), f("edge", "enum", "Timeline end").of(&["start", "end"])]),
    on("every", "On a schedule", "Every hour, day, week or month", "Dates", "any", vec![f("unit", "enum", "Every").of(&["hour", "day", "week", "month"]).req(), f("interval", "number", "How many"), f("at", "time", "At"), f("weekday", "number", "Weekday").help("1 is Monday, 7 is Sunday"), f("day", "number", "Day of month")]),
    on("update_posted", "Comment is posted", "When someone comments on an item", "Collaboration", "board", vec![]),
    on("file_added", "File is added", "When a file is attached to an item", "Collaboration", "board", vec![f("column", "column", "File column").of(&["file"])]),
    on("form_submitted", "Form is submitted", "When a form creates an item", "Collaboration", "board", vec![]),
    on("time_tracked", "Time is tracked", "When time is logged on an item", "Time", "board", vec![]),
    on("timer_stopped", "Timer stops", "When a running timer is stopped", "Time", "board", vec![]),
    on("record_changed", "Record changes", "When a company, deal, invoice or any other record is created or changed", "Business", "global", vec![f("resource", "resource", "Record type").req(), f("field", "field", "Field").help("Leave empty for any change"), f("from", "value", "From"), f("to", "value", "To")]),
    on("record_created", "Record is created", "When a company, deal, invoice, project or any other record is added", "Business", "global", vec![f("resource", "resource", "Record type").req()]),
    on("record_date_arrives", "Record's date arrives", "On, before or after a date on a record: an invoice's due date, an agreement's renewal", "Business", "global", vec![f("resource", "resource", "Record type").req(), f("field", "field", "Date").of(&["date"]).req(), f("offset_days", "number", "Days after").help("0 is the day itself, -30 is thirty days before"), f("at", "time", "At")]),
    on("record_schedule", "On a schedule, for each record", "Every day, week or month, once for each record that matches the conditions", "Business", "global", vec![f("resource", "resource", "Record type").req(), f("unit", "enum", "Every").of(&["hour", "day", "week", "month"]).req(), f("interval", "number", "How many"), f("at", "time", "At"), f("weekday", "number", "Weekday").help("1 is Monday, 7 is Sunday"), f("day", "number", "Day of month")]),
    on("record_commented", "Comment on a record", "When someone comments on a record", "Business", "global", vec![f("resource", "resource", "Record type").req()]),
    on("cover_started", "Cover starts", "When colleagues take over the work of somebody who is away or leaves", "Business", "global", vec![]),
    on("cover_ended", "Cover ends", "When somebody is back and unfinished work returns to them", "Business", "global", vec![]),
    on("onboarding_started", "Onboarding starts", "When somebody's plan for the first weeks begins", "Business", "global", vec![]),
    on("onboarding_finished", "Onboarding is finished", "When somebody has done every step they need", "Business", "global", vec![]),
    on("onboarding_step_done", "Onboarding step is done", "When a step is finished, and approved where that is needed", "Business", "global", vec![]),
    on("onboarding_step_late", "Onboarding step is late", "Once, the morning after a needed step should have been done", "Business", "global", vec![]),
    on("webhook_received", "Webhook is received", "When another system calls this automation's address", "Integrations", "any", vec![]),
]);

pub static ACTIONS: LazyLock<Vec<Spec>> = LazyLock::new(|| vec![
    act("set_status", "Set status", "Change a status", "Columns", vec![f("column", "column", "Status column").of(&["status", "dropdown"]), f("value", "status_value", "To").req()]),
    act("set_column", "Set a column", "Write a value into any column", "Columns", vec![f("column", "column", "Column").req(), f("value", "value", "Value").req()]),
    act("clear_column", "Clear a column", "Empty a column", "Columns", vec![f("column", "column", "Column").req()]),
    act("set_date", "Set a date", "Set a date relative to today", "Columns", vec![f("column", "column", "Date column").of(DATES).req(), f("offset_days", "number", "Days from today")]),
    act("increase_number", "Change a number", "Add to or subtract from a number", "Columns", vec![f("column", "column", "Number column").of(&["number", "rating", "progress"]).req(), f("by", "number", "By").help("Negative numbers subtract")]),
    act("assign", "Assign people", "Put people in a people column", "People", vec![f("column", "column", "People column").of(&["people"]), f("people", "users", "People").req(), f("mode", "enum", "How").of(&["add", "replace"])]),
    act("round_robin", "Assign in turn", "Give each new item to the next person on a list", "People", vec![f("column", "column", "People column").of(&["people"]), f("user_ids", "users", "People").req()]),
    act_free("create_item", "Create an item", "Add an item to this or another board", "Items", vec![f("board_id", "board", "Board"), f("group_id", "group", "Group"), f("name", "text", "Name").req(), f("cells", "cells", "Values")]),
    act("create_subitem", "Create a subitem", "Add a subitem", "Items", vec![f("name", "text", "Name").req(), f("cells", "subcells", "Values")]),
    act("duplicate_item", "Duplicate the item", "Make a copy", "Items", vec![]),
    act("move_to_group", "Move to group", "Move the item to another group", "Items", vec![f("group_id", "group", "Group").req()]),
    act("move_to_board", "Move to board", "Move the item to another board, keeping matching columns", "Items", vec![f("board_id", "board", "Board").req(), f("group_id", "group", "Group")]),
    act("archive_item", "Archive the item", "Take it off the board, keep it in the archive", "Items", vec![]),
    act("delete_item", "Delete the item", "Move it to the trash", "Items", vec![]),
    act("connect_item", "Connect to an item", "Link to another item", "Items", vec![f("column", "column", "Connection column").of(&["relation"]).req(), f("item_id", "text", "Item id").req().help("Usually {created.id}")]),
    act("shift_dependents", "Shift dependent dates", "Move the dates of items that wait for this one", "Dependencies", vec![f("days", "number", "Days").help("Leave empty to move by as much as this item moved")]),
    act_free("notify", "Notify", "Send a notification", "Communication", vec![f("to", "users", "To").req(), f("message", "text", "Message").req()]),
    act_free("send_email", "Send an email", "Email anyone", "Communication", vec![f("to", "text", "To").req().help("Addresses separated by commas, or assignees, creator, actor"), f("subject", "text", "Subject").req(), f("body", "long", "Message").req()]),
    act("post_update", "Post a comment", "Comment on the item", "Communication", vec![f("body", "long", "Comment").req()]),
    act("start_timer", "Start a timer", "Start tracking time for whoever triggered this, or the assignee", "Time", vec![]),
    act("stop_timer", "Stop timers", "Stop every timer running on the item", "Time", vec![]),
    act("create_doc", "Create a doc", "Start a doc attached to the item", "Items", vec![f("title", "text", "Title").req(), f("body", "long", "Text"), f("column", "column", "Doc column").of(&["doc"])]),
    act_free("create_record", "Create a record", "Add a company, deal, project or any other record", "Business", vec![f("resource", "resource", "Record type").req(), f("values", "fields", "Values").req()]),
    act_free("update_record", "Update a record", "Change the record that triggered this, or another one", "Business", vec![f("resource", "resource", "Record type").req(), f("record_id", "text", "Record id"), f("values", "fields", "Values").req()]),
    act_free("remind_invoice", "Send a payment reminder", "Email the client about an unpaid invoice", "Business", vec![f("record_id", "text", "Invoice id").help("Leave empty for the invoice that triggered this"), f("subject", "text", "Subject"), f("message", "long", "Message").help("Leave empty for the usual text. The outstanding amount and due date are added")]),
    act_free("call_webhook", "Call a webhook", "Send the data to another system", "Integrations", vec![f("url", "url", "Address").req(), f("method", "enum", "Method").of(&["POST", "PUT", "PATCH", "GET", "DELETE"]), f("body", "json", "Body").help("Leave empty to send the item")]),
    act_free("start_onboarding", "Start a plan for a person", "Begin onboarding, a new role or leaving, with everything planned", "Business", vec![f("person", "text", "Person").help("Leave empty for the person the record is about"), f("plan_ids", "plans", "Plans").help("Leave empty for the plans that fit their role"), f("purpose", "enum", "What for").of(&["onboarding", "new_role", "project", "leaving"])]),
]);

/// Steps only workflows have: they decide what happens next instead of doing something.
pub static FLOW: LazyLock<Vec<Spec>> = LazyLock::new(|| {
    const UNITS: &[&str] = &["minutes", "hours", "days", "working_days", "weeks"];
    vec![
        act_free("wait", "Wait", "For a while, until a date, or until something happens", "Flow", vec![f("mode", "enum", "Wait for").of(&["time", "date", "condition", "event"]).req(), f("amount", "number", "How long"), f("unit", "enum", "Unit").of(UNITS), f("at", "time", "Continue at"), f("field", "text", "Date"), f("offset_days", "number", "Days after"), f("timeout_amount", "number", "Give up after"), f("timeout_unit", "enum", "Unit").of(UNITS)]),
        act_free("if", "If", "Take a different path depending on the values", "Flow", vec![f("subject", "enum", "Look at").of(&["trigger", "each"])]),
        act_free("for_each", "For each", "Repeat steps for subitems, linked items or records", "Flow", vec![f("over", "enum", "Repeat for").of(&["subitems", "linked", "items", "records"]).req(), f("column", "column", "Connection column").of(&["relation"]), f("board_id", "board", "Board"), f("resource", "resource", "Record type"), f("field", "text", "Linked by").help("The field that points at the record that triggered this"), f("limit", "number", "At most").help("Up to 200")]),
        act_free("approval", "Ask for approval", "Wait until someone says yes or no", "Flow", vec![f("title", "text", "Question").req(), f("message", "long", "Details"), f("approvers", "users", "Who decides").req(), f("rule", "enum", "Needed").of(&["any", "all"]), f("not_starter", "bool", "Whoever started this can't approve it"), f("due_amount", "number", "Answer within"), f("due_unit", "enum", "Unit").of(UNITS), f("remind_amount", "number", "Remind after"), f("remind_unit", "enum", "Unit").of(UNITS), f("escalate_to", "users", "Then ask"), f("on_due", "enum", "Without an answer").of(&["decline", "approve", "wait"])]),
        act_free("stop", "Stop here", "End this run", "Flow", vec![f("reason", "text", "Reason")]),
    ]
});
pub fn find<'a>(list: &'a [Spec], ty: &str) -> Option<&'a Spec> { list.iter().find(|s| s.ty == ty) }

/// (category, name, description, trigger, actions). Settings left out are the ones the editor asks for.
type Recipe = (&'static str, &'static str, &'static str, Value, Value);
fn recipes() -> Vec<Recipe> { vec![
    ("Status", "Notify on status change", "When a status changes to something, notify someone", json!({"type":"status_changed"}), json!([{"type":"notify","to":["assignees"],"message":"{item.name} changed status"}])),
    ("Status", "Move finished work", "When a status changes to done, move the item to a group", json!({"type":"status_changed"}), json!([{"type":"move_to_group"}])),
    ("Status", "Archive finished work", "When a status changes to done, archive the item", json!({"type":"status_changed"}), json!([{"type":"archive_item"}])),
    ("Status", "Stamp the finish date", "When a status changes to done, set a date to today", json!({"type":"status_changed"}), json!([{"type":"set_date","offset_days":0}])),
    ("Status", "Hand over to the next person", "When a status changes, assign someone and tell them", json!({"type":"status_changed"}), json!([{"type":"assign","mode":"replace"},{"type":"notify","to":["assignees"],"message":"{item.name} is ready for you"}])),
    ("Status", "Escalate when stuck", "When a status changes to stuck, tell the creator and comment", json!({"type":"status_changed"}), json!([{"type":"notify","to":["creator"],"message":"{item.name} is stuck"},{"type":"post_update","body":"Marked as stuck by {user.name}. What is blocking this?"}])),
    ("Status", "Copy to another board", "When a status changes, create an item on another board", json!({"type":"status_changed"}), json!([{"type":"create_item","name":"{item.name}"}])),
    ("Status", "Move to another board", "When a status changes, move the item to another board", json!({"type":"status_changed"}), json!([{"type":"move_to_board"}])),
    ("New items", "Assign new items to their creator", "When an item is created, assign whoever created it", json!({"type":"item_created"}), json!([{"type":"assign","people":["creator"]}])),
    ("New items", "Share out new items", "When an item is created, assign the next person in turn", json!({"type":"item_created"}), json!([{"type":"round_robin"}])),
    ("New items", "Give new items a due date", "When an item is created, set a due date a week from today", json!({"type":"item_created"}), json!([{"type":"set_date","offset_days":7}])),
    ("New items", "Start with a status", "When an item is created, set its status", json!({"type":"item_created"}), json!([{"type":"set_status"}])),
    ("New items", "Add a checklist", "When an item is created, add the usual subitems", json!({"type":"item_created"}), json!([{"type":"create_subitem","name":"Plan"},{"type":"create_subitem","name":"Do"},{"type":"create_subitem","name":"Review"}])),
    ("New items", "Start a brief", "When an item is created, create a doc for it", json!({"type":"item_created"}), json!([{"type":"create_doc","title":"{item.name} brief","body":"Goal\n\nScope\n\nRisks"}])),
    ("New items", "Tell the team about new items", "When an item is created, notify people", json!({"type":"item_created"}), json!([{"type":"notify","message":"{user.name} added {item.name}"}])),
    ("Dates", "Remind before the due date", "Three days before a date, notify the assignees", json!({"type":"date_arrives","offset_days":-3,"at":"09:00"}), json!([{"type":"notify","to":["assignees"],"message":"{item.name} is due in 3 days"}])),
    ("Dates", "Due today", "On the due date, notify the assignees", json!({"type":"date_arrives","offset_days":0,"at":"09:00"}), json!([{"type":"notify","to":["assignees"],"message":"{item.name} is due today"}])),
    ("Dates", "Chase overdue work", "A day after the due date, comment and notify", json!({"type":"date_arrives","offset_days":1,"at":"09:00"}), json!([{"type":"notify","to":["assignees","creator"],"message":"{item.name} is overdue"},{"type":"post_update","body":"This was due yesterday."}])),
    ("Dates", "Change status when a date arrives", "When a date arrives, set a status", json!({"type":"date_arrives","offset_days":0,"at":"00:05"}), json!([{"type":"set_status"}])),
    ("Dates", "Email a customer before a date", "Before a date, send an email", json!({"type":"date_arrives","offset_days":-1,"at":"10:00"}), json!([{"type":"send_email","subject":"Tomorrow: {item.name}","body":"Hello,\n\nA reminder that {item.name} is planned for tomorrow."}])),
    ("Dates", "Keep the plan moving", "When a date changes, shift the dates that depend on it", json!({"type":"column_changed"}), json!([{"type":"shift_dependents"}])),
    ("Recurring", "Weekly task", "Every Monday, create an item", json!({"type":"every","unit":"week","weekday":1,"at":"08:00"}), json!([{"type":"create_item","name":"Weekly review {today}"}])),
    ("Recurring", "Daily task", "Every day, create an item", json!({"type":"every","unit":"day","at":"08:00"}), json!([{"type":"create_item","name":"Daily check {today}"}])),
    ("Recurring", "Monthly task", "On the first of each month, create an item", json!({"type":"every","unit":"month","day":1,"at":"08:00"}), json!([{"type":"create_item","name":"Month-end close {today}"}])),
    ("Recurring", "Weekly nudge", "Every Friday, comment on the items that match your conditions", json!({"type":"every","unit":"week","weekday":5,"at":"14:00"}), json!([{"type":"post_update","body":"Please update this before the weekend."}])),
    ("People", "Note new assignments", "When someone is assigned, comment on the item", json!({"type":"person_assigned"}), json!([{"type":"post_update","body":"{user.name} changed who is responsible."}])),
    ("People", "Start when assigned", "When someone is assigned, set the status", json!({"type":"person_assigned"}), json!([{"type":"set_status"}])),
    ("People", "Email on assignment", "When someone is assigned, email them", json!({"type":"person_assigned"}), json!([{"type":"send_email","to":"assignees","subject":"You're on {item.name}","body":"{user.name} assigned you to {item.name}.\n\n{item.url}"}])),
    ("Subitems", "Finish the parent", "When all subitems are done, set the parent's status", json!({"type":"all_subitems_done"}), json!([{"type":"set_status"}])),
    ("Subitems", "Tell the owner subitems are done", "When all subitems are done, notify the assignees", json!({"type":"all_subitems_done"}), json!([{"type":"notify","to":["assignees"],"message":"Every subitem of {item.name} is done"}])),
    ("Subitems", "Reopen the parent", "When a subitem is added, set the parent's status", json!({"type":"subitem_created"}), json!([{"type":"set_status","target":"parent"}])),
    ("Dependencies", "Say when work can start", "When everything an item waits for is done, notify the assignees", json!({"type":"dependency_done"}), json!([{"type":"notify","to":["assignees"],"message":"{item.name} is unblocked"}])),
    ("Dependencies", "Unblock automatically", "When dependencies are done, set a status", json!({"type":"dependency_done"}), json!([{"type":"set_status"}])),
    ("Forms", "Thank the sender", "When a form is submitted, email the sender", json!({"type":"form_submitted"}), json!([{"type":"send_email","subject":"We received your request","body":"Thank you. We have your request \"{item.name}\" and will be in touch."}])),
    ("Forms", "Route requests", "When a form is submitted, assign someone in turn and notify them", json!({"type":"form_submitted"}), json!([{"type":"round_robin"},{"type":"notify","to":["assignees"],"message":"New request: {item.name}"}])),
    ("Buttons", "One-click done", "When a button is clicked, finish the item", json!({"type":"button_clicked"}), json!([{"type":"set_status"},{"type":"set_date","offset_days":0}])),
    ("Buttons", "One-click follow-up", "When a button is clicked, create a follow-up item and connect it", json!({"type":"button_clicked"}), json!([{"type":"create_item","name":"Follow up: {item.name}"},{"type":"connect_item","item_id":"{created.id}"}])),
    ("Buttons", "Ask for approval", "When a button is clicked, email a request", json!({"type":"button_clicked"}), json!([{"type":"send_email","subject":"Approval needed: {item.name}","body":"{user.name} asks you to approve {item.name}.\n\n{item.url}"}])),
    ("Time", "Track time with status", "When a status changes to working, start a timer", json!({"type":"status_changed"}), json!([{"type":"start_timer"}])),
    ("Time", "Stop the clock", "When a status changes to done, stop running timers", json!({"type":"status_changed"}), json!([{"type":"stop_timer"}])),
    ("Time", "Comment when a timer stops", "When a timer stops, leave a note", json!({"type":"timer_stopped"}), json!([{"type":"post_update","body":"{user.name} finished a work session."}])),
    ("Files", "Review new files", "When a file is added, set a status and notify", json!({"type":"file_added"}), json!([{"type":"set_status"},{"type":"notify","to":["creator"],"message":"A file was added to {item.name}"}])),
    ("Conversation", "Notify on comments", "When someone comments, notify the assignees", json!({"type":"update_posted"}), json!([{"type":"notify","to":["assignees"],"message":"{user.name} commented on {item.name}"}])),
    ("Business", "Start delivery when a deal is won", "When a deal changes stage, create a project", json!({"type":"record_changed","resource":"deals","field":"stage_id"}), json!([{"type":"create_record","resource":"projects","values":{"name":"{record.name}","company_id":"{record.company_id}","deal_id":"{record.id}"}}])),
    ("Business", "Follow up on new companies", "When a company is added, create a follow-up task", json!({"type":"record_changed","resource":"companies"}), json!([{"type":"create_record","resource":"activities","values":{"kind":"task","subject":"Welcome {record.name}","company_id":"{record.id}"}}])),
    ("Business", "Tell people about a project at risk", "When a project's health changes to at risk, notify", json!({"type":"record_changed","resource":"projects","field":"health","to":"at_risk"}), json!([{"type":"notify","message":"{record.name} is at risk"}])),
    ("Integrations", "Create items from another system", "When a webhook is received, create an item", json!({"type":"webhook_received"}), json!([{"type":"create_item","name":"{payload.title}"}])),
    ("Integrations", "Send changes elsewhere", "When a status changes, call a webhook", json!({"type":"status_changed"}), json!([{"type":"call_webhook","method":"POST"}])),
] }

pub static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    let slug = |s: &str| s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>();
    json!({
        "triggers": TRIGGERS.iter().map(Spec::json).collect::<Vec<_>>(), "actions": ACTIONS.iter().map(Spec::json).collect::<Vec<_>>(),
        "tokens": ["{item.name}", "{item.key}", "{item.url}", "{item.group}", "{column.<key>}", "{user.name}", "{user.email}", "{today}", "{board.name}", "{parent.name}", "{created.id}", "{created.name}", "{record.<field>}", "{record.<link>.<field>}", "{each.<field>}", "{approval.decision}", "{approval.by}", "{approval.note}", "{payload.<path>}"],
        "flow": FLOW.iter().map(Spec::json).collect::<Vec<_>>(), "templates": super::templates::all(),
        "figures": super::engine::FIGURES.iter().map(|(r, k, l)| json!({"resource": r, "key": k, "label": l})).collect::<Vec<_>>(),
        "recipes": recipes().into_iter().map(|(category, name, about, trigger, actions)| json!({"key": slug(name), "name": name, "description": about, "category": category, "trigger": trigger, "conditions": {}, "actions": actions})).collect::<Vec<_>>()
    })
});

#[cfg(test)]
mod tests {
    use super::*;
    /// Recipes only use settings that exist, and leave out only what the editor will ask for.
    #[test]
    fn recipes_fit_the_specs() {
        let all = recipes(); assert!(all.len() >= 40, "{}", all.len());
        let mut names: Vec<_> = all.iter().map(|r| r.1).collect(); names.sort(); names.dedup(); assert_eq!(names.len(), all.len());
        for (_, name, _, trigger, actions) in &all {
            for (list, step) in std::iter::once((&*TRIGGERS, trigger)).chain(actions.as_array().unwrap().iter().map(|a| (&*ACTIONS, a))) {
                let spec = find(list, step["type"].as_str().unwrap()).unwrap_or_else(|| panic!("{name}: {step}"));
                for k in step.as_object().unwrap().keys().filter(|k| *k != "type") { assert!(spec.fields.iter().any(|f| f.name == k), "{name}: {k}"); }
            }
        }
    }
}
