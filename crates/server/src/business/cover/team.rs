//! Who could take a piece: free in exactly these days, right for the work, and able to open it. And a proposal for all of it at once.
use super::{work::{Period, Piece, r2}, plan::Choice};
use crate::{ctx::{Tx, Who}, error::Result, platform::become_who};
use chrono::NaiveDate;
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub struct Mate {
    pub id: Uuid, pub name: String, user: Value, role: Option<(Uuid, String)>, skills: Vec<String>, teams: Vec<Uuid>, pub who: Who,
    /// Hours they work on each day, holidays and time off taken out, and what is booked on them already.
    cap: BTreeMap<NaiveDate, f64>, load: BTreeMap<NaiveDate, f64>,
    boards: HashSet<Uuid>, projects: HashSet<Uuid>, /** Projects they are part of, with their role there. */ on: HashMap<Uuid, Option<Uuid>>,
    pub tasks: usize, pub took: f64, /** Approver of documents. */ approves: bool, /** Time off they have asked for and nobody decided about yet. */ asks: bool,
}
impl Mate {
    pub fn free_on(&self, d: &NaiveDate) -> f64 { (self.cap.get(d).copied().unwrap_or(0.0) - self.load.get(d).copied().unwrap_or(0.0)).max(0.0) }
    fn within(&self, a: NaiveDate, z: NaiveDate) -> impl Iterator<Item = (&NaiveDate, &f64)> { self.cap.range(a..=z).filter(|(_, c)| **c > 0.0) }
    pub fn works(&self, a: NaiveDate, z: NaiveDate) -> bool { self.within(a, z).next().is_some() }
    /// Free hours in these days. Below zero for somebody who has too much already.
    pub fn free(&self, a: NaiveDate, z: NaiveDate) -> f64 { self.cap.range(a..=z).map(|(d, c)| c - self.load.get(d).copied().unwrap_or(0.0)).sum() }
    /// The most hours that fit when they are spread over these days as a booking is: evenly, by how long each day is.
    fn room(&self, a: NaiveDate, z: NaiveDate) -> f64 { let whole: f64 = self.within(a, z).map(|x| x.1).sum(); self.within(a, z).map(|(d, c)| self.free_on(d) * whole / c).fold(f64::INFINITY, f64::min).min(whole).max(0.0) }
    fn book(&mut self, a: NaiveDate, z: NaiveDate, hours: f64) { let whole: f64 = self.within(a, z).map(|x| x.1).sum(); if whole <= 0.0 { return; } let l: Vec<(NaiveDate, f64)> = self.within(a, z).map(|(d, c)| (*d, hours * c / whole)).collect(); for (d, h) in l { *self.load.entry(d).or_default() += h; } self.took += hours; }
    /// A task has no fixed hours in a day, so it goes where there is room, soonest first.
    fn fill(&mut self, a: NaiveDate, z: NaiveDate, mut hours: f64) { self.took += hours; let days: Vec<NaiveDate> = self.within(a, z).map(|x| *x.0).collect(); for d in &days { let h = self.free_on(d).min(hours); *self.load.entry(*d).or_default() += h; hours -= h; } if hours > 0.0 && let Some(d) = days.last() { *self.load.entry(*d).or_default() += hours; } }
    pub fn full(&self) -> Vec<NaiveDate> { self.cap.iter().filter(|(d, c)| self.load.get(d).copied().unwrap_or(0.0) > **c + 0.01).map(|x| *x.0).collect() }
}
pub struct Team { pub mates: Vec<Mate>, them: Mark, /** What the caller may open for others: boards, and projects. */ opens: (HashSet<Uuid>, bool), /** Hours left of what somebody takes on a project, which its tasks use up. */ within: HashMap<(Uuid, Uuid), f64> }
struct Mark { role: Option<Uuid>, skills: Vec<String>, teams: Vec<Uuid>, on: HashMap<Uuid, Option<Uuid>> }

type Row = (Uuid, String, Option<String>, Option<String>, Option<String>, Option<Uuid>, Option<String>, Vec<String>, Vec<Uuid>);
pub async fn load(tx: &mut Tx, p: &Period, pieces: &[Piece]) -> Result<Team> {
    let (a, z) = (p.first(), p.last()); let user = p.user;
    let rows: Vec<Row> = sqlx::query_as("select u.id, u.name, u.color, u.avatar_url, u.title, r.id, r.name, coalesce(p.skills, '{}'), array(select m2.team_id from team_members m2 join teams t on t.id = m2.team_id and t.deleted_at is null where m2.user_id = u.id)
        from memberships m join users u on u.id = m.user_id left join people_profiles p on p.user_id = u.id and p.deleted_at is null left join job_roles r on r.id = p.job_role_id and r.deleted_at is null where m.org_id = cur_org() and m.role <> 'guest' and (m.active or u.id = $1) order by u.name, u.id").bind(user).fetch_all(&mut *tx.c).await?;
    let mut cap: HashMap<Uuid, BTreeMap<NaiveDate, f64>> = HashMap::new(); let mut busy = cap.clone();
    // Somebody whose own work is covered in these days is away, whether or not it says so in the time off.
    for (u, d, c) in sqlx::query_as::<_, (Uuid, NaiveDate, f64)>("select d.user_id, d.day, case when exists (select 1 from cover_plans l where l.user_id = d.user_id and l.status in ('planned','active') and not l.half_day and l.deleted_at is null and d.day between l.start_date and coalesce(l.end_date, 'infinity')) then 0 else d.capacity end::float8 from people_days($1, $2) d where d.contract > 0").bind(a).bind(z).fetch_all(&mut *tx.c).await? { cap.entry(u).or_default().insert(d, c); }
    for (u, d, h) in sqlx::query_as::<_, (Uuid, NaiveDate, f64)>("select user_id, day, sum(net)::float8 from booking_days($1, $2) where user_id is not null and user_id <> $3 and not tentative group by 1, 2").bind(a).bind(z).bind(user).fetch_all(&mut *tx.c).await? { busy.entry(u).or_default().insert(d, h); }
    let projects: Vec<Uuid> = pieces.iter().filter_map(|x| x.project.as_ref().map(|p| p.0)).collect::<HashSet<_>>().into_iter().collect(); let boards: Vec<Uuid> = pieces.iter().filter_map(|x| x.board.as_ref().map(|b| b.0)).collect::<HashSet<_>>().into_iter().collect();
    let mut on: HashMap<Uuid, HashMap<Uuid, Option<Uuid>>> = HashMap::new();
    for (u, pr, r) in sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>("select user_id, project_id, job_role_id from project_members where project_id = any($1) and deleted_at is null union all select manager_id, id, null from projects where id = any($1) and manager_id is not null union all select distinct user_id, project_id, job_role_id from bookings where project_id = any($1) and user_id is not null and deleted_at is null and end_date >= $2 - 60").bind(&projects).bind(p.today).fetch_all(&mut *tx.c).await? { let e = on.entry(u).or_default().entry(pr).or_default(); if e.is_none() { *e = r; } }
    let able: HashSet<Uuid> = sqlx::query_scalar("select m.user_id from memberships m where m.org_id = cur_org() and m.active and (m.role in ('owner','admin','manager') or (m.grants || m.bundle_grants) && '{finance:read,finance:write}')").fetch_all(&mut *tx.c).await?.into_iter().collect();
    let asks: HashSet<Uuid> = sqlx::query_scalar("select distinct user_id from time_off where status = 'requested' and deleted_at is null and start_date <= $2 and end_date >= $1").bind(a).bind(z).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let mut opens: HashSet<Uuid> = HashSet::new(); for b in &boards { if crate::platform::board_access(tx, *b).await? == "owner" { opens.insert(*b); } }
    let add = crate::crud::resource("project_members")?; let adds = tx.who.can_on(add, Access::Write);
    let mut them = Mark { role: None, skills: vec![], teams: vec![], on: on.get(&user).cloned().unwrap_or_default() }; let mut mates = vec![];
    for (uid, name, color, avatar, title, role, role_name, skills, teams) in rows {
        if uid == user { them.role = role; them.skills = skills.iter().map(|s| s.to_lowercase()).collect(); them.teams = teams; continue; }
        let Some(who) = crate::platform::member(tx, uid).await? else { continue }; if who.views_only() || who.sql_role() == "guest" { continue; }
        let me = become_who(tx, who.clone()).await?;
        let seen = async { Ok::<_, crate::error::Error>((sqlx::query_scalar::<_, Uuid>("select id from boards where id = any($1) and board_access(id) in ('owner','editor')").bind(&boards).fetch_all(&mut *tx.c).await?, if tx.who.can(Module::Projects, Access::Read) { sqlx::query_scalar::<_, Uuid>("select id from projects where id = any($1)").bind(&projects).fetch_all(&mut *tx.c).await? } else { vec![] })) }.await;
        become_who(tx, me).await?; let seen = seen?;
        mates.push(Mate { id: uid, user: json!({"id": uid, "name": name, "color": color, "avatar_url": avatar, "title": title}), name, role: role.zip(role_name), skills, teams, who, cap: cap.remove(&uid).unwrap_or_default(), load: busy.remove(&uid).unwrap_or_default(), boards: seen.0.into_iter().collect(), projects: seen.1.into_iter().collect(), on: on.remove(&uid).unwrap_or_default(), tasks: 0, took: 0.0, approves: able.contains(&uid), asks: asks.contains(&uid) });
    }
    Ok(Team { mates, them, opens: (opens, adds), within: HashMap::new() })
}
/// What keeps somebody from the work, and whether the caller could open it for them.
pub struct Shut { pub why: String, pub object_type: &'static str, pub object: Uuid, pub title: String, pub may_add: bool }
impl Team {
    pub fn at(&self, id: Uuid) -> Option<usize> { self.mates.iter().position(|m| m.id == id) }
    pub fn shut(&self, m: &Mate, x: &Piece) -> Option<Shut> {
        if let Some((b, n)) = &x.board && !m.boards.contains(b) { return Some(Shut { why: format!("Can't work on the board {n}"), object_type: "board", object: *b, title: n.clone(), may_add: self.opens.0.contains(b) }); }
        if x.kind == "booking" && let Some((p, n)) = &x.project && !m.projects.contains(p) { return Some(Shut { why: format!("Can't open the project {n}"), object_type: "project", object: *p, title: n.clone(), may_add: self.opens.1 && m.who.can(Module::Projects, Access::Read) }); }
        None
    }
    /// Things only certain people can take at all, whatever is opened for them.
    pub fn never(&self, m: &Mate, x: &Piece) -> Option<String> {
        match x.kind { "approvals" if !m.approves => Some("Doesn't approve documents".into()), "task" | "booking" | "meeting" | "approvals" => None, "recurring" if x.board.is_some() => None,
            k => crate::platform::resource_for(k).or_else(|| crate::platform::resource_for(&x.object_type)).filter(|r| !m.who.can_on(r, Access::Write)).map(|r| format!("Can't change {}", r.label.to_lowercase())) }
    }
    /// Points and reasons, best first.
    fn fit(&self, m: &Mate, x: &Piece, p: &Period) -> (f64, Vec<String>) {
        let (mut n, mut why) = (0.0, vec![]); let (a, z) = x.span(p);
        if x.others.contains(&m.id) { n += 60.0; why.push(if x.kind == "meeting" { "Is invited already".into() } else { "Already on it".into() }); }
        if let Some((pr, name)) = &x.project {
            if self.within.contains_key(&(m.id, *pr)) { n += 25.0; if !m.on.contains_key(pr) { why.push(format!("Takes other work on {name}")); } }
            if let Some(role) = m.on.get(pr) { n += 40.0; let theirs = x.role.or(self.them.on.get(pr).copied().flatten()).or(self.them.role); let own = role.or(m.role.as_ref().map(|r| r.0)); if own.is_some() && own == theirs { n += 20.0; why.push(format!("Same role on {name}")); } else { why.push(format!("Works on {name}")); } }
        }
        if let Some((r, name)) = &m.role && Some(*r) == x.role.or(self.them.role) { n += 30.0; why.push(format!("Is a {name} too")); }
        let same: Vec<&str> = m.skills.iter().filter(|s| self.them.skills.contains(&s.to_lowercase())).map(String::as_str).collect(); if !same.is_empty() { n += (same.len() as f64 * 8.0).min(24.0); why.push(format!("Same skills: {}", same.iter().take(3).copied().collect::<Vec<_>>().join(", "))); }
        if m.teams.iter().any(|t| self.them.teams.contains(t)) { n += 10.0; why.push("Same team".into()); }
        let (a, z) = if x.kind == "task" && x.hours.is_none() { (p.first(), p.last()) } else { (a, z) }; let free = m.free(a, z).max(0.0); n += (free / x.hours.unwrap_or(4.0).max(1.0)).min(1.0) * 10.0; n -= m.tasks as f64 * 1.5;
        if !p.for_good() || x.hours.is_some() { why.push(format!("{} h free in these days", r2(free))); }
        (n, why)
    }
    /// Whether it fits beside what they have, and how many hours of it do.
    fn room(&self, m: &Mate, x: &Piece, p: &Period) -> f64 {
        let (a, z) = x.span(p); let h = x.hours.unwrap_or(0.0);
        match x.kind { "booking" => m.room(a, z).min(h), "task" => { let inside = x.project.as_ref().and_then(|q| self.within.get(&(m.id, q.0))).copied().unwrap_or(0.0); if inside + 0.01 >= h && inside > 0.0 { return h; } m.within(a, z).map(|(d, _)| m.free_on(d)).sum::<f64>().min(h) } _ => 0.0 }
    }
    pub fn take(&mut self, i: usize, x: &Piece, hours: Option<f64>, p: &Period) {
        let (a, z) = x.span(p); let m = &mut self.mates[i]; let h = hours.or(x.hours).unwrap_or(0.0);
        match x.kind {
            "booking" => { m.book(a, z, h); if let Some((q, _)) = &x.project { *self.within.entry((m.id, *q)).or_default() += h; } }
            // The hours booked for a project are where its tasks get done; counting both would fill people up twice.
            "task" => { m.tasks += 1; let inside = x.project.as_ref().and_then(|q| self.within.get_mut(&(m.id, q.0))); let mut left = h; if let Some(w) = inside { let use_ = w.min(left); *w -= use_; left -= use_; }
            if left > 0.0 { m.fill(a, z, left); } }
            _ => m.tasks += 1,
        }
    }
    /// Everybody who could, best first, and those who can't with the reason.
    pub fn candidates(&self, x: &Piece, p: &Period) -> Vec<Value> {
        let (a, z) = x.span(p); let mut l: Vec<((bool, bool), f64, Value)> = self.mates.iter().map(|m| {
            let shut = self.shut(m, x); let never = self.never(m, x); let works = p.for_good() || m.works(a, z); let (n, why) = self.fit(m, x, p); let before = m.free(a, z); let h = x.hours.unwrap_or(0.0); let fits = self.room(m, x, p); let ok = never.is_none() && shut.is_none() && works;
            let not = never.clone().or_else(|| (!works).then(|| "Is away then".into())).or_else(|| shut.as_ref().map(|s| s.why.clone()));
            ((!ok, ok && fits + 0.01 < h), -n, json!({"user": m.user, "role": m.role.as_ref().map(|r| json!({"id": r.0, "name": r.1})), "can": ok, "why_not": not, "may_add": never.is_none() && works && shut.as_ref().is_some_and(|s| s.may_add), "opens": shut.as_ref().map(|s| json!({"object_type": s.object_type, "object_id": s.object, "title": s.title})),
                "reasons": if ok { why } else { vec![] }, "free_before": r2(before), "free_after": r2(before - h), "fits": r2(fits), "all_fits": ok && fits + 0.01 >= h, "note": m.asks.then_some("Has asked for time off in these days")}))
        }).collect();
        l.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))); l.into_iter().map(|x| x.2).collect()
    }
    /// The load of everybody who takes something, before and after.
    pub fn loads(&self, before: &HashMap<Uuid, f64>, p: &Period) -> Vec<Value> {
        self.mates.iter().filter(|m| m.tasks > 0 || m.took > 0.0).map(|m| { let b = before.get(&m.id).copied().unwrap_or(0.0); json!({"user": m.user, "tasks": m.tasks, "hours": r2(m.took), "free_before": r2(b), "free_after": r2(m.free(p.first(), p.last())), "too_full": m.full(), "note": m.asks.then_some("Has asked for time off in these days")}) }).collect()
    }
    pub fn free_now(&self, p: &Period) -> HashMap<Uuid, f64> { self.mates.iter().map(|m| (m.id, m.free(p.first(), p.last()))).collect() }

    /// Somebody for every piece that isn't chosen yet, without filling anybody up. Booked hours first, because tasks follow them.
    pub fn suggest(&mut self, pieces: &[&Piece], p: &Period) -> (Vec<(Choice, Vec<String>)>, Vec<Value>) {
        let mut order: Vec<&&Piece> = pieces.iter().filter(|x| x.may.contains(&"give")).collect(); let rank = |k: &str| match k { "booking" => 0, "task" => 1, _ => 2 };
        order.sort_by(|a, b| rank(a.kind).cmp(&rank(b.kind)).then(b.hours.unwrap_or(0.0).total_cmp(&a.hours.unwrap_or(0.0))).then(a.due.cmp(&b.due)).then(a.key.cmp(&b.key)));
        let (mut out, mut nobody) = (vec![], vec![]);
        for x in order {
            let (a, z) = x.span(p); let need = x.hours.unwrap_or(0.0);
            let mut l: Vec<(usize, f64, Vec<String>, f64)> = self.mates.iter().enumerate().filter(|(_, m)| self.shut(m, x).is_none() && self.never(m, x).is_none() && (p.for_good() || m.works(a, z))).map(|(i, m)| { let (n, w) = self.fit(m, x, p); (i, n, w, self.room(m, x, p)) }).collect();
            l.sort_by(|a, b| b.1.total_cmp(&a.1).then(self.mates[a.0].took.total_cmp(&self.mates[b.0].took)));
            if l.is_empty() { nobody.push(json!({"key": x.key, "why": if self.mates.iter().any(|m| self.never(m, x).is_none() && (p.for_good() || m.works(a, z))) { "Nobody who is there may open it" } else { "Nobody who could do it is there in these days" }, "hours": x.hours.map(r2)})); continue; }
            if let Some((i, _, why, _)) = l.iter().find(|c| c.3 + 0.01 >= need).cloned() { self.take(i, x, None, p); out.push((Choice::give(&x.key, vec![(self.mates[i].id, None)]), why)); continue; }
            if x.kind != "booking" { nobody.push(json!({"key": x.key, "why": "Everybody who could do it is full", "hours": x.hours.map(r2)})); continue; }
            // Shared between up to three people. Whole quarters of an hour are what people plan in.
            let (mut left, mut to, mut why) = (need, vec![], vec![]);
            for (i, _, w, room) in l { if to.len() == 3 || left < 0.25 { break; } let h = if room >= left { left } else { (room * 4.0).floor() / 4.0 }; if h < 1.0 { continue; } self.take(i, x, Some(h), p); to.push((self.mates[i].id, Some(r2(h)))); if why.is_empty() { why = w; } left -= h; }
            if to.is_empty() { nobody.push(json!({"key": x.key, "why": "Everybody who could do it is full", "hours": r2(need)})); continue; }
            if left > 0.01 { nobody.push(json!({"key": x.key, "why": format!("{} of {} h fit nobody", r2(left), r2(need)), "hours": r2(left)})); }
            if to.len() > 1 { why.insert(0, "Shared, because it is too much for one person".into()); } out.push((Choice::give(&x.key, to), why));
        }
        (out, nobody)
    }
}
