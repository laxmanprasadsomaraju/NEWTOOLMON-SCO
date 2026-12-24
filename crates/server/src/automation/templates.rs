//! Workflows a consulting business starts from. Settings only the organisation knows are left out; the editor asks for them.
use serde_json::{Value, json};

#[allow(clippy::too_many_arguments)]
fn t(key: &str, category: &str, name: &str, about: &str, triggers: Value, conditions: Value, settings: Value, flow: Value) -> Value {
    json!({"key": key, "category": category, "name": name, "description": about, "definition": {"triggers": triggers, "conditions": conditions, "settings": settings, "flow": flow}})
}
pub fn all() -> Vec<Value> {
    let once = json!({"repeat": "once"}); let one = json!({"repeat": "one_at_a_time"});
    let unpaid = json!({"field": "status", "op": "in", "value": ["sent", "viewed", "overdue", "partially_paid"]});
    vec![
        t("won_deal", "Sales", "Won deal to project kickoff", "When a deal reaches your won stage, set up the project, plan the kickoff call and check two weeks later that it happened",
            json!([{"type": "record_changed", "resource": "deals", "field": "stage_id"}]), json!({}), once.clone(), json!([
                {"id": "project", "type": "create_record", "resource": "projects", "values": {"name": "{record.name}", "company_id": "{record.company_id}", "contact_id": "{record.contact_id}", "deal_id": "{record.id}", "manager_id": "{record.owner_id}", "status": "planned"}},
                {"id": "call", "type": "create_record", "resource": "activities", "values": {"kind": "meeting", "subject": "Kickoff with {record.company}", "company_id": "{record.company_id}", "deal_id": "{record.id}", "owner_id": "{record.owner_id}"}},
                {"id": "tell", "type": "notify", "to": ["assignees"], "message": "{record.name} is won. The project and a kickoff call are ready for you to plan."},
                {"id": "pause", "type": "wait", "mode": "time", "amount": 10, "unit": "working_days", "at": "09:00"},
                {"id": "check", "type": "notify", "to": ["assignees"], "message": "Two weeks ago {record.name} was won. Has the kickoff taken place?"}])),
        t("invoice_chasing", "Finance", "Chase unpaid invoices", "From the due date on, wait a few days, remind the client twice, then ask someone to call. Stops by itself once the invoice is paid",
            json!([{"type": "record_date_arrives", "resource": "documents", "field": "due_date", "offset_days": 0, "at": "09:00"}]), json!({"and": [{"field": "kind", "op": "in", "value": ["invoice", "prepayment_invoice"]}, unpaid]}), one.clone(), json!([
                {"id": "grace", "type": "wait", "mode": "condition", "conditions": {"field": "status", "op": "in", "value": ["paid", "void"]}, "timeout_amount": 3, "timeout_unit": "days", "timeout": [
                    {"id": "first", "type": "remind_invoice"},
                    {"id": "week", "type": "wait", "mode": "condition", "conditions": {"field": "status", "op": "in", "value": ["paid", "void"]}, "timeout_amount": 7, "timeout_unit": "days", "timeout": [
                        {"id": "second", "type": "remind_invoice", "subject": "Second reminder: invoice {record.number}"},
                        {"id": "again", "type": "wait", "mode": "condition", "conditions": {"field": "status", "op": "in", "value": ["paid", "void"]}, "timeout_amount": 7, "timeout_unit": "days", "timeout": [
                            {"id": "ask", "type": "notify", "to": ["assignees", {"kind": "role", "id": "owner"}], "message": "{record.company} still owes {record.balance} {record.currency} on {record.number}. Two reminders went out; it may be time to call."}]}]}]}])),
        t("budget_warning", "Projects", "Budget warning", "Every morning, find active projects that used more than 80% of their budget, tell whoever runs them, and tell the managers if nothing is done about it",
            json!([{"type": "record_schedule", "resource": "projects", "unit": "day", "at": "08:30"}]), json!({"and": [{"field": "status", "op": "eq", "value": "active"}, {"field": "budget_used_pct", "op": "gte", "value": 80}]}), one.clone(), json!([
                {"id": "tell", "type": "notify", "to": ["assignees"], "message": "{record.name} has used {record.budget_used_pct}% of its budget. Look at the plan, or agree more with the client."},
                {"id": "recover", "type": "wait", "mode": "condition", "conditions": {"or": [{"field": "budget_used_pct", "op": "lt", "value": 80}, {"field": "status", "op": "ne", "value": "active"}]}, "timeout_amount": 5, "timeout_unit": "working_days", "timeout": [
                    {"id": "up", "type": "notify", "to": [{"kind": "role", "id": "manager"}, {"kind": "role", "id": "owner"}], "message": "{record.name} is at {record.budget_used_pct}% of its budget, and has been over 80% for a week."}]}])),
        t("client_onboarding", "Clients", "Onboard a new client", "When a client is added, plan the welcome, collect what you need and check in after a month",
            json!([{"type": "record_created", "resource": "companies"}, {"type": "record_changed", "resource": "companies", "field": "kind", "to": "client"}]), json!({"field": "kind", "op": "eq", "value": "client"}), once.clone(), json!([
                {"id": "welcome", "type": "create_record", "resource": "activities", "values": {"kind": "task", "subject": "Welcome {record.name}", "body": "Introduce the team and agree how you work together.", "company_id": "{record.id}", "owner_id": "{record.owner_id}"}},
                {"id": "details", "type": "if", "branches": [{"name": "Billing address missing", "conditions": {"or": [{"field": "address", "op": "empty"}, {"field": "vat_number", "op": "empty"}]}, "steps": [
                    {"id": "ask", "type": "create_record", "resource": "activities", "values": {"kind": "task", "subject": "Ask {record.name} for billing details", "company_id": "{record.id}", "owner_id": "{record.owner_id}"}}]}], "else": []},
                {"id": "month", "type": "wait", "mode": "time", "amount": 30, "unit": "days", "at": "09:00"},
                {"id": "checkin", "type": "create_record", "resource": "activities", "values": {"kind": "call", "subject": "First month with {record.name}: how is it going?", "company_id": "{record.id}", "owner_id": "{record.owner_id}"}}])),
        t("expense_approval", "Finance", "Approve expenses by amount", "Small expenses are approved at once, larger ones go to a manager, and big ones need every owner",
            json!([{"type": "record_changed", "resource": "expenses", "field": "status", "to": "submitted"}]), json!({}), json!({"repeat": "one_at_a_time"}), json!([
                {"id": "size", "type": "if", "branches": [
                    {"name": "Up to 50", "conditions": {"field": "amount_base", "op": "lte", "value": 50}, "steps": [{"id": "small", "type": "update_record", "resource": "expenses", "values": {"status": "approved"}}]},
                    {"name": "Over 1,000", "conditions": {"field": "amount_base", "op": "gt", "value": 1000}, "steps": [
                        {"id": "big", "type": "approval", "title": "Approve {record.name}: {record.amount} {record.currency}", "message": "Submitted by {record.user}. Every owner has to agree.", "approvers": [{"kind": "role", "id": "owner"}], "rule": "all", "due_amount": 5, "due_unit": "working_days", "remind_amount": 2, "remind_unit": "working_days", "on_due": "wait",
                            "approved": [{"id": "big_yes", "type": "update_record", "resource": "expenses", "values": {"status": "approved"}}], "declined": [{"id": "big_no", "type": "update_record", "resource": "expenses", "values": {"status": "rejected"}}, {"id": "big_tell", "type": "notify", "to": ["assignees"], "message": "{record.name} was declined by {approval.by}. {approval.note}"}]}]}],
                  "else": [{"id": "medium", "type": "approval", "title": "Approve {record.name}: {record.amount} {record.currency}", "message": "Submitted by {record.user}.", "approvers": [{"kind": "role", "id": "manager"}, {"kind": "role", "id": "admin"}, {"kind": "role", "id": "owner"}], "rule": "any", "due_amount": 3, "due_unit": "working_days", "remind_amount": 1, "remind_unit": "working_days", "escalate_to": [{"kind": "role", "id": "owner"}], "on_due": "wait",
                      "approved": [{"id": "yes", "type": "update_record", "resource": "expenses", "values": {"status": "approved"}}], "declined": [{"id": "no", "type": "update_record", "resource": "expenses", "values": {"status": "rejected"}}, {"id": "no_tell", "type": "notify", "to": ["assignees"], "message": "{record.name} was declined by {approval.by}. {approval.note}"}]}]}])),
        t("contract_renewal", "Clients", "Contract renewal", "Sixty days before an agreement renews or ends, ask its owner to decide and follow up when nothing happens",
            json!([{"type": "record_date_arrives", "resource": "agreements", "field": "renewal_date", "offset_days": -60, "at": "09:00"}]), json!({}), one, json!([
                {"id": "decide", "type": "approval", "title": "Renew {record.title}?", "message": "It renews or ends on {record.renewal_date}. Approve to prepare the renewal, decline to let it end.", "approvers": ["assignees"], "rule": "any", "due_amount": 14, "due_unit": "days", "remind_amount": 7, "remind_unit": "days", "escalate_to": [{"kind": "role", "id": "owner"}], "on_due": "wait",
                    "approved": [{"id": "prepare", "type": "create_record", "resource": "activities", "values": {"kind": "task", "subject": "Prepare the renewal of {record.title}", "company_id": "{record.company_id}", "owner_id": "{record.owner_id}"}}],
                    "declined": [{"id": "end", "type": "create_record", "resource": "activities", "values": {"kind": "task", "subject": "Tell the client that {record.title} ends", "company_id": "{record.company_id}", "owner_id": "{record.owner_id}"}}]}])),
        t("timesheet_reminder", "Time", "Timesheet reminder", "On Friday afternoon remind everyone whose timesheet is still open, and again on Monday",
            json!([{"type": "every", "unit": "week", "weekday": 5, "at": "15:00"}]), json!({}), json!({}), json!([
                {"id": "friday", "type": "for_each", "over": "records", "resource": "timesheets", "conditions": {"and": [{"field": "status", "op": "eq", "value": "open"}, {"field": "week_start", "op": "within", "value": "this_week"}]}, "limit": 200, "steps": [{"id": "nudge", "type": "notify", "to": ["assignees"], "message": "Please finish and submit your timesheet for this week."}]},
                {"id": "weekend", "type": "wait", "mode": "time", "amount": 1, "unit": "working_days", "at": "10:00"},
                {"id": "monday", "type": "for_each", "over": "records", "resource": "timesheets", "conditions": {"and": [{"field": "status", "op": "eq", "value": "open"}, {"field": "week_start", "op": "within", "value": "last_week"}]}, "limit": 200, "steps": [{"id": "again", "type": "notify", "to": ["assignees"], "message": "Last week's timesheet is still open. Please submit it today."}]}])),
        t("request_intake", "Work", "Request intake", "When a form is submitted, share out the request, ask for a decision and tell the sender",
            json!([{"type": "form_submitted"}]), json!({}), json!({}), json!([
                {"id": "share", "type": "round_robin"},
                {"id": "decide", "type": "approval", "title": "Take on \"{item.name}\"?", "message": "{item.url}", "approvers": ["assignees"], "rule": "any", "due_amount": 2, "due_unit": "working_days", "remind_amount": 1, "remind_unit": "working_days", "on_due": "wait",
                    "approved": [{"id": "plan", "type": "create_subitem", "name": "Plan the work"}, {"id": "note", "type": "post_update", "body": "Accepted by {approval.by}."}],
                    "declined": [{"id": "why", "type": "post_update", "body": "Declined by {approval.by}. {approval.note}"}, {"id": "put_away", "type": "archive_item"}]}])),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{catalog::{ACTIONS, FLOW, TRIGGERS, find}, flow};
    fn walk(name: &str, steps: &[Value], ids: &mut Vec<String>) {
        for s in steps {
            let ty = s["type"].as_str().unwrap();
            let spec = find(&ACTIONS, ty).or_else(|| find(&FLOW, ty)).unwrap_or_else(|| panic!("{name}: {ty}"));
            for k in s.as_object().unwrap().keys() { assert!(["id", "type", "conditions", "branches", "else", "steps", "timeout", "approved", "declined"].contains(&k.as_str()) || spec.fields.iter().any(|f| f.name == k), "{name}: {ty}.{k}"); }
            ids.push(s["id"].as_str().unwrap().into());
            for (_, l) in flow::inside(s) { walk(name, l, ids); }
        }
    }
    #[test]
    fn templates_use_settings_that_exist() {
        for t in all() {
            let (name, d) = (t["name"].as_str().unwrap(), &t["definition"]);
            for x in d["triggers"].as_array().unwrap() { let spec = find(&TRIGGERS, x["type"].as_str().unwrap()).unwrap(); for k in x.as_object().unwrap().keys().filter(|k| *k != "type") { assert!(spec.fields.iter().any(|f| f.name == k), "{name}: {k}"); } }
            let mut ids = vec![]; walk(name, d["flow"].as_array().unwrap(), &mut ids);
            let n = ids.len(); ids.sort(); ids.dedup(); assert_eq!(n, ids.len(), "{name}");
        }
    }
}
