//! Guesses what each table and column should become. Everything here is a default the user can change.
use super::{Col, Row, Table, values::{self, People}};
use crate::{ctx::{App, Tx, Who}, error::{Result, bad}};
use keystead_core::{infer, registry};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Header slugs that mean the same thing on any board. The first match in a table wins.
const BOARD: &[(&str, &[&str])] = &[
    ("name", &["name", "title", "task", "task_name", "item", "item_name", "summary", "subject", "card", "card_name", "issue"]),
    ("group", &["group", "group_name", "section", "section_column", "list", "list_name", "bucket", "bucket_name"]),
    ("id", &["id", "item_id", "task_id", "issue_key", "card_id", "external_id", "key", "record_id"]),
    ("parent", &["parent", "parent_id", "parent_task", "parent_key", "parent_item"]),
    ("description", &["description", "task_content", "details", "body"]),
    ("comment", &["comment", "comments"]),
];
/// Headers other systems use for our fields, beyond the field's own name.
const FIELDS: &[(&str, &str, &[&str])] = &[
    ("companies", "name", &["company", "company_name", "account", "account_name", "organisation", "organization", "client", "client_name", "customer", "customer_name"]),
    ("companies", "website", &["url", "web", "domain", "homepage"]), ("companies", "vat_number", &["vat", "vat_no", "vatno", "tax_id", "tax_number"]), ("companies", "reg_number", &["registration_number", "company_number"]),
    ("companies", "size", &["employees", "company_size"]), ("companies", "address", &["billing_address", "street_address"]), ("companies", "kind", &["type", "company_type"]), ("companies", "owner_id", &["account_manager", "manager"]),
    ("contacts", "first_name", &["given_name", "firstname"]), ("contacts", "last_name", &["surname", "family_name", "lastname"]), ("contacts", "name", &["full_name", "contact", "contact_name", "person"]),
    ("contacts", "position", &["job_title", "title", "role"]), ("contacts", "email", &["e_mail", "email_address"]), ("contacts", "phone", &["mobile", "telephone", "phone_number"]), ("contacts", "company_id", &["organisation", "organization", "account", "account_name", "company_name"]),
    ("companies", "email", &["e_mail", "email_address"]), ("companies", "phone", &["telephone", "phone_number"]),
    ("deals", "name", &["deal", "deal_name", "opportunity", "opportunity_name", "title"]), ("deals", "value", &["amount", "deal_value", "deal_size"]), ("deals", "stage_id", &["deal_stage", "status"]), ("deals", "expected_close", &["close_date", "expected_close_date", "closing_date"]), ("deals", "company_id", &["client", "customer", "account", "organization"]), ("deals", "source", &["lead_source"]),
    ("projects", "name", &["project", "project_name", "title"]), ("projects", "company_id", &["client", "customer"]), ("projects", "manager_id", &["project_manager", "owner"]), ("projects", "due_date", &["end_date", "deadline"]), ("projects", "budget_amount", &["budget"]),
    ("products", "code", &["sku", "product_code"]), ("products", "name", &["product", "product_name", "service", "item"]), ("products", "price", &["unit_price", "list_price", "sales_price"]), ("products", "cost", &["unit_cost", "buying_price"]),
    ("time_entries", "minutes", &["duration", "time_spent", "duration_minutes"]), ("time_entries", "hours", &["hours", "duration_hours", "time_h"]), ("time_entries", "user_id", &["user", "person", "employee", "member"]), ("time_entries", "note", &["description", "comment", "notes"]), ("time_entries", "date", &["start_date", "day"]), ("time_entries", "item_id", &["task", "task_name"]),
    ("documents", "number", &["invoice", "invoice_no", "invoice_number", "quote_number", "document_number", "no"]), ("documents", "company_id", &["client", "customer", "supplier", "vendor", "company_name"]), ("documents", "issue_date", &["date", "invoice_date"]), ("documents", "due_date", &["deadline", "payment_due"]), ("documents", "kind", &["type", "document_type"]),
    ("documents", "line:name", &["item", "line_item", "product", "description"]), ("documents", "line:quantity", &["quantity", "qty"]), ("documents", "line:unit_price", &["unit_price", "price", "rate"]), ("documents", "line:tax_rate", &["tax_rate", "vat_rate", "vat", "tax"]), ("documents", "line:unit", &["unit"]),
    ("expenses", "name", &["expense", "description", "title"]), ("expenses", "supplier_id", &["vendor", "supplier", "merchant"]), ("expenses", "user_id", &["employee", "person"]), ("expenses", "amount", &["total", "sum"]),
];
/// Two or more of these headers and the table is probably that kind of record.
const TELLS: &[(&str, &[&str])] = &[
    ("contacts", &["first_name", "last_name", "firstname", "lastname", "given_name", "surname", "job_title", "birthday"]),
    ("documents", &["invoice_number", "invoice_no", "quote_number", "invoice_date", "unit_price", "quantity", "qty"]),
    ("companies", &["company_name", "account_name", "vat_number", "vat_no", "vat", "industry", "website", "registration_number", "company_size"]),
    ("deals", &["deal", "deal_name", "deal_stage", "pipeline", "expected_close", "close_date", "deal_value", "probability", "opportunity"]),
    ("products", &["sku", "product_code", "product_name", "list_price", "unit_cost"]),
    ("time_entries", &["hours", "minutes", "duration", "time_spent", "billable", "timer"]),
];

const NAMES: &[(&str, &[&str])] = &[("companies", &["companies", "company", "clients", "customers", "accounts", "suppliers", "organisations", "organizations"]), ("contacts", &["contacts", "people", "leads"]), ("deals", &["deals", "opportunities"]), ("products", &["products", "price_list"])];

/// The field a header most likely means on a resource, `new` when nothing fits.
fn resource_field(resource: &str, header: &str) -> Option<String> {
    let h = infer::slug(header); let r = registry::get(resource)?;
    if let Some(f) = r.fields.iter().find(|f| !f.readonly && (f.name == h || f.name.strip_suffix("_id") == Some(h.as_str()))) { return Some(f.name.into()); }
    if let Some(a) = FIELDS.iter().find(|a| a.0 == resource && a.2.contains(&h.as_str())) { return Some(a.1.into()); }
    matches!(h.as_str(), "id" | "external_id" | "record_id").then(|| "id".into()).or_else(|| (resource == "contacts" && h == "name").then(|| "name".into()))
}

/// Suggested target per column for a chosen destination, in column order.
pub async fn columns(tx: &mut Tx, t: &Table, target: &str, board: Option<Uuid>) -> Result<Vec<String>> {
    if target == "skip" { return Ok(vec!["skip".into(); t.cols.len()]); }
    // A source that names its own fields knows better than the header does.
    if target == t.target && board.is_none() && t.cols.iter().all(|c| !c.target.is_empty()) { return Ok(t.cols.iter().map(|c| c.target.clone()).collect()); }
    let mut used: Vec<String> = vec![];
    let mut claim = |s: Option<String>| -> String { match s { Some(s) if !used.contains(&s) => { used.push(s.clone()); s } _ => "new".into() } };
    if target != "board" {
        crate::crud::resource(target)?;
        return Ok(t.cols.iter().map(|c| claim(resource_field(target, &c.name))).collect());
    }
    let existing: Vec<(String, String)> = match board { Some(b) => sqlx::query_as("select key, name from columns where board_id = $1 and scope = 'item' and deleted_at is null and board_access(board_id) <> 'none'").bind(b).fetch_all(&mut *tx.c).await?, None => vec![] };
    // The most specific header wins a role: "Item name" beats "Issue" whichever comes first.
    let mut roles: BTreeMap<usize, &str> = BTreeMap::new();
    for (role, names) in BOARD {
        if t.cols.iter().any(|c| c.target == *role) { continue; }
        let pos = names.iter().find_map(|n| t.cols.iter().position(|c| infer::slug(&c.name) == *n && !(*role == "id" && c.ty == "status")));
        if let Some(i) = pos && !roles.contains_key(&i) { roles.insert(i, role); }
    }
    if !roles.values().any(|r| *r == "name") && !t.cols.iter().any(|c| c.target == "name") && let Some(i) = (0..t.cols.len()).find(|i| t.cols[*i].ty == "text" && !roles.contains_key(i)).or((!t.cols.is_empty()).then_some(0)) { roles.insert(i, "name"); }
    Ok(t.cols.iter().enumerate().map(|(i, c)| {
        // Suggestions made for a resource don't carry over to a board.
        if !c.target.is_empty() && (t.target == "board" || matches!(c.target.as_str(), "id" | "name" | "skip")) && !(c.target == "new" && board.is_some()) { return c.target.clone(); }
        if let Some(r) = roles.get(&i) { return r.to_string(); }
        claim(existing.iter().find(|(k, n)| infer::slug(n) == infer::slug(&c.name) || *k == infer::slug(&c.name)).map(|(k, _)| k.clone()))
    }).collect())
}

fn table_target(t: &Table) -> String {
    let heads: Vec<String> = t.cols.iter().map(|c| infer::slug(&c.name)).collect();
    // A file called “clients” that holds a website or a phone number is about clients.
    let file = infer::slug(&t.name); let named = NAMES.iter().find(|n| n.1.contains(&file.as_str())).map(|n| n.0); let reach = heads.iter().any(|h| ["email", "e_mail", "phone", "telephone"].contains(&h.as_str()));
    TELLS.iter().map(|(r, tells)| { let n = heads.iter().filter(|h| tells.contains(&h.as_str())).count(); (if named == Some(*r) && (n > 0 || reach) { n + 2 } else { n }, r) }).filter(|(n, _)| *n >= 2).max_by_key(|(n, _)| *n).map_or("board".into(), |(_, r)| r.to_string())
}

/// Types the untyped columns from a sample of rows, fills in suggestions and opens the job for review.
pub async fn finish(app: &App, who: Who, job: Uuid, mut tables: Vec<Table>) -> Result<()> {
    if tables.is_empty() || tables.iter().all(|t| t.rows == 0) { return bad("There is nothing to import: no rows were found"); }
    let mut tx = Tx::begin(&app.pool, who).await?;
    let people = People::load(&mut tx).await?;
    let month_first: bool = sqlx::query_scalar("select base_currency = 'USD' from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let mut named: BTreeMap<String, Option<Uuid>> = BTreeMap::new();
    for (i, t) in tables.iter_mut().enumerate() {
        let rows: Vec<Value> = sqlx::query_scalar("select data from import_rows where job_id = $1 and table_no = $2 order by row_no limit 5000").bind(job).bind(i as i32).fetch_all(&mut *tx.c).await?;
        let rows: Vec<Row> = rows.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
        for c in &mut t.cols {
            let vals: Vec<&Value> = rows.iter().filter_map(|r| r.cells.get(&c.key)).filter(|v| !values::is_blank(v)).collect();
            if c.ty.is_empty() { infer_col(c, &vals, month_first, &people); } else { c.format.month_first = month_first; }
        }
        if t.target.is_empty() { t.target = table_target(t); }
        let to = columns(&mut tx, t, &t.target, None).await?;
        for (c, to) in t.cols.iter_mut().zip(to) { c.target = to; }
        let refs_user = |c: &Col| c.ty == "people" || registry::get(&t.target).and_then(|r| r.field(&c.target)).is_some_and(|f| f.kind == registry::Kind::Ref("users"));
        for c in t.cols.iter().filter(|c| refs_user(c)) { for r in &rows { if let Some(v) = r.cells.get(&c.key) { for (n, id) in people.read(v) { if named.len() < 1000 { named.insert(n, id); } } } } }
    }
    let list: Vec<Value> = named.into_iter().map(|(v, id)| json!({"value": v, "user_id": id, "name": id.map(|i| people.name(i))})).collect();
    let (mut tables, mut list) = (json!(tables), json!(list)); super::scrub(&mut tables); super::scrub(&mut list);
    sqlx::query("update import_jobs set tables = $2, people = $3, status = 'draft' where id = $1").bind(job).bind(tables).bind(list).execute(&mut *tx.c).await?;
    tx.commit().await
}

fn infer_col(c: &mut Col, vals: &[&Value], month_first: bool, people: &People) {
    // Typed values (spreadsheet numbers and booleans, JSON) already say what they are.
    if !vals.is_empty() && vals.iter().all(|v| v.is_boolean()) { c.ty = "checkbox".into(); return; }
    let numeric = !vals.is_empty() && vals.iter().all(|v| v.is_number());
    let texts: Vec<String> = vals.iter().map(|v| if let Value::String(s) = v { s.clone() } else { values::text(v) }).collect();
    let g = infer::infer(&c.name, &texts.iter().map(String::as_str).collect::<Vec<_>>(), month_first, &|s| people.find(s).is_some());
    c.ty = if numeric && !matches!(g.ty, "checkbox" | "date") { "number" } else { g.ty }.into();
    c.format = g.format;
    if let Some(u) = g.unit { c.settings = json!({"unit": u, "unit_position": if u == "%" { "right" } else { "left" }}); }
    if g.multiple { c.settings = json!({"multiple": true}); }
}
