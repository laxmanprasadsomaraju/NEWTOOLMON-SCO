//! Reading other programs' calendars (RFC 5545): events with their recurrences, exceptions and time zones, as the
//! occurrences inside a window.
use chrono::{DateTime, Datelike, Days, LocalResult, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)] pub struct Attendee { pub email: String, pub name: String, pub answer: &'static str }
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    /// The event's own id and its original start: stays the same when the occurrence is moved.
    pub key: String,
    pub title: String, pub start: DateTime<Utc>, pub end: DateTime<Utc>,
    /// First and last day, for whole days.
    pub days: Option<(NaiveDate, NaiveDate)>,
    pub location: String, pub url: String, pub organizer: String, pub attendees: Vec<Attendee>,
    /// accepted, tentative, waiting or declined, by the reader.
    pub answer: &'static str, pub free: bool, pub private: bool,
}
#[derive(Debug, Default)] pub struct Feed { pub name: String, pub events: Vec<Occurrence>, /** The limit was reached; the rest is left out. */ pub cut: bool }
pub struct Window<'a> { pub from: DateTime<Utc>, pub to: DateTime<Utc>, /** Where times without a zone are. */ pub home: Tz, /** The reader's addresses, lower case. */ pub me: &'a [String], pub limit: usize }

#[derive(Debug, Clone, Default)] struct Prop { name: String, params: Vec<(String, String)>, value: String }
impl Prop {
    fn param(&self, k: &str) -> &str { self.params.iter().find(|p| p.0 == k).map_or("", |p| &p.1) }
    fn text(&self) -> String { let mut out = String::new(); let mut c = self.value.chars(); while let Some(x) = c.next() { if x == '\\' { match c.next() { Some('n' | 'N') => out.push('\n'), Some(y) => out.push(y), None => {} } } else { out.push(x) } } out.trim().into() }
}
fn prop(line: &str) -> Option<Prop> {
    let (mut parts, mut quoted, mut from) = (vec![], false, 0);
    for (i, c) in line.char_indices() { match c {
        '"' => quoted = !quoted,
        ';' if !quoted => { parts.push(&line[from..i]); from = i + 1; }
        ':' if !quoted => {
            parts.push(&line[from..i]); let mut p = parts.into_iter();
            return Some(Prop { name: p.next()?.trim().to_uppercase(), params: p.filter_map(|x| x.split_once('=')).map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string())).collect(), value: line[i + 1..].to_string() });
        }
        _ => {}
    } }
    None
}
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in text.trim_start_matches('\u{feff}').split('\n') { let l = l.strip_suffix('\r').unwrap_or(l); match (l.strip_prefix([' ', '\t']), out.last_mut()) { (Some(rest), Some(last)) => last.push_str(rest), _ => out.push(l.to_string()) } }
    out
}

/// A zone described inside the file, for names nobody else knows: (starts, rule, offset in seconds).
type Own = Vec<(NaiveDateTime, Option<Rule>, i32)>;
#[derive(Debug, Clone, Copy, PartialEq)] enum Zone { Utc, Named(Tz), Own(usize) }
struct Zones { names: HashMap<String, usize>, own: Vec<Own>, home: Tz }
impl Zones {
    fn find(&self, name: &str) -> Zone {
        if name.is_empty() { return Zone::Named(self.home); }
        let tail = |n: usize| { let p: Vec<&str> = name.trim_matches('/').split('/').collect(); p[p.len().saturating_sub(n)..].join("/") };
        if let Some(t) = [name.to_string(), tail(2), tail(3)].iter().find_map(|n| n.parse::<Tz>().ok()).or_else(|| windows(name)) { return Zone::Named(t); }
        self.names.get(name).map_or(Zone::Named(self.home), |i| Zone::Own(*i))
    }
    fn utc(&self, z: Zone, t: NaiveDateTime) -> DateTime<Utc> {
        match z {
            Zone::Utc => t.and_utc(), Zone::Named(tz) => local(tz, t),
            Zone::Own(i) => {
                // The change that came last before `t`, in this year or the one before.
                let near = t.checked_sub_months(Months::new(13)).unwrap_or(t);
                let last = self.own[i].iter().filter_map(|(s, r, off)| { let at = match r { None => Some(*s).filter(|s| *s <= t), Some(r) => r.expand(*s, t, 4000).into_iter().rfind(|x| *x >= near && *x <= t).or(Some(*s).filter(|s| *s <= t)) }; at.map(|a| (a, *off)) }).max_by_key(|x| x.0);
                (t - TimeDelta::seconds(last.or_else(|| self.own[i].first().map(|x| (x.0, x.2))).map_or(0, |x| x.1).into())).and_utc()
            }
        }
    }
    fn local(&self, z: Zone, t: DateTime<Utc>) -> NaiveDateTime { match z { Zone::Utc => t.naive_utc(), Zone::Named(tz) => t.with_timezone(&tz).naive_local(), Zone::Own(_) => t.naive_utc() + (t.naive_utc() - self.utc(z, t.naive_utc()).naive_utc()) } }
}
/// Wall-clock time as an instant. A time skipped by daylight saving is read with the offset from before the change; of one that comes twice, the first counts.
pub fn local(tz: Tz, t: NaiveDateTime) -> DateTime<Utc> {
    match tz.from_local_datetime(&t) {
        LocalResult::Single(d) | LocalResult::Ambiguous(d, _) => d.with_timezone(&Utc),
        LocalResult::None => { let before = t - TimeDelta::hours(3); tz.from_local_datetime(&before).earliest().map_or_else(|| t.and_utc(), |d| (d + TimeDelta::hours(3)).with_timezone(&Utc)) }
    }
}

#[derive(Debug, Clone, Copy)] struct Stamp { at: NaiveDateTime, zone: Zone, day: bool }
fn number(s: &str) -> Option<NaiveDateTime> {
    let d = NaiveDate::parse_from_str(s.get(..8)?, "%Y%m%d").ok()?;
    Some(d.and_time(match s.get(8..) { None | Some("") => NaiveTime::MIN, Some(t) => { let t = t.strip_prefix('T')?; NaiveTime::parse_from_str(&format!("{:0<6}", t.get(..6).unwrap_or(t)), "%H%M%S").ok()? } }))
}
fn stamp(p: &Prop, v: &str, z: &Zones) -> Option<Stamp> {
    let v = v.trim(); let day = p.param("VALUE") == "DATE" || v.len() == 8;
    Some(Stamp { at: number(v.trim_end_matches('Z'))?, zone: if v.ends_with('Z') { Zone::Utc } else { z.find(p.param("TZID")) }, day })
}
fn duration(s: &str) -> Option<TimeDelta> {
    let (neg, s) = match s.strip_prefix('-') { Some(r) => (true, r), None => (false, s.trim_start_matches('+')) };
    let mut n = 0i64; let mut total = 0i64;
    for c in s.strip_prefix('P')?.chars() { match c { '0'..='9' => n = n.checked_mul(10)?.checked_add(c as i64 - 48)?, 'T' => {} _ => { total = total.checked_add(n.checked_mul(match c { 'W' => 604800, 'D' => 86400, 'H' => 3600, 'M' => 60, 'S' => 1, _ => return None })?)?; n = 0; } } }
    TimeDelta::try_seconds(if neg { -total } else { total })
}

#[derive(Debug, Clone, Copy, PartialEq)] enum Freq { Year, Month, Week, Day }
#[derive(Debug, Clone)]
pub struct Rule { freq: Freq, every: u32, count: Option<usize>, until: Option<(String, bool)>, days: Vec<(i32, Weekday)>, monthdays: Vec<i32>, yeardays: Vec<i32>, weeks: Vec<i32>, months: Vec<u32>, pos: Vec<i32>, hours: Vec<u32>, minutes: Vec<u32>, start: Weekday, end: Option<NaiveDateTime> }
fn weekday(s: &str) -> Option<Weekday> { Some(match s { "MO" => Weekday::Mon, "TU" => Weekday::Tue, "WE" => Weekday::Wed, "TH" => Weekday::Thu, "FR" => Weekday::Fri, "SA" => Weekday::Sat, "SU" => Weekday::Sun, _ => return None }) }
impl Rule {
    /// `None` for rules by the hour or less, and for what can't be read.
    pub fn parse(s: &str) -> Option<Rule> {
        let mut r = Rule { freq: Freq::Day, every: 1, count: None, until: None, days: vec![], monthdays: vec![], yeardays: vec![], weeks: vec![], months: vec![], pos: vec![], hours: vec![], minutes: vec![], start: Weekday::Mon, end: None };
        let mut seen = false;
        for (k, v) in s.trim().split(';').filter_map(|p| p.split_once('=')) {
            let v = v.trim().to_uppercase(); let ints = || v.split(',').filter_map(|x| x.trim().parse::<i32>().ok()).collect::<Vec<_>>(); let some = || ints().into_iter().filter_map(|x| u32::try_from(x).ok()).collect::<Vec<_>>();
            match k.trim().to_uppercase().as_str() {
                "FREQ" => { r.freq = match v.as_str() { "YEARLY" => Freq::Year, "MONTHLY" => Freq::Month, "WEEKLY" => Freq::Week, "DAILY" => Freq::Day, _ => return None }; seen = true; }
                "INTERVAL" => r.every = v.parse().ok().filter(|n| *n > 0)?, "COUNT" => r.count = Some(v.parse().ok()?), "UNTIL" => r.until = Some((v.trim_end_matches('Z').to_string(), v.ends_with('Z'))),
                "BYDAY" => for d in v.split(',') { let d = d.trim(); let at = d.len().checked_sub(2)?; let n = d.get(..at)?; r.days.push((if n.is_empty() { 0 } else { n.trim_start_matches('+').parse().ok()? }, weekday(d.get(at..)?)?)); },
                "BYMONTHDAY" => r.monthdays = ints(), "BYYEARDAY" => r.yeardays = ints(), "BYWEEKNO" => r.weeks = ints(), "BYSETPOS" => r.pos = ints(), "BYMONTH" => r.months = some(), "BYHOUR" => r.hours = some(), "BYMINUTE" => r.minutes = some(), "WKST" => r.start = weekday(&v)?,
                _ => {}
            }
        }
        seen.then_some(r)
    }
    fn end_in(&mut self, z: &Zones, zone: Zone) { self.end = self.until.as_ref().and_then(|(v, utc)| { let t = number(v)?; Some(if v.len() == 8 { t.date().and_hms_opt(23, 59, 59)? } else if *utc { z.local(zone, t.and_utc()) } else { t }) }); }
    fn fits(&self, d: NaiveDate, s: NaiveDate) -> bool {
        let last = |y: i32, m: u32| NaiveDate::from_ymd_opt(if m == 12 { y + 1 } else { y }, m % 12 + 1, 1).and_then(|x| x.pred_opt()).map_or(30, |x| x.day() as i32);
        let len = if d.leap_year() { 366 } else { 365 };
        let has = |list: &[i32], n: i32, of: i32| list.iter().any(|x| *x == n || *x < 0 && of + 1 + x == n);
        if !self.months.is_empty() && !self.months.contains(&d.month()) || !self.monthdays.is_empty() && !has(&self.monthdays, d.day() as i32, last(d.year(), d.month())) || !self.yeardays.is_empty() && !has(&self.yeardays, d.ordinal() as i32, len) { return false; }
        if !self.weeks.is_empty() { let w = d.iso_week(); let of = NaiveDate::from_ymd_opt(w.year(), 12, 28).map_or(52, |x| x.iso_week().week() as i32); if !has(&self.weeks, w.week() as i32, of) { return false; } }
        if !self.days.is_empty() {
            let month = self.freq == Freq::Month || self.freq == Freq::Year && !self.months.is_empty();
            let (n, of) = if month { (d.day() as i32, last(d.year(), d.month())) } else { (d.ordinal() as i32, len) };
            let ordinals = matches!(self.freq, Freq::Month | Freq::Year);
            if !self.days.iter().any(|(nth, w)| *w == d.weekday() && (*nth == 0 || !ordinals || *nth == (n - 1) / 7 + 1 || *nth == -((of - n) / 7 + 1))) { return false; }
        }
        let free = self.days.is_empty() && self.monthdays.is_empty() && self.yeardays.is_empty() && self.weeks.is_empty();
        !free || match self.freq { Freq::Day => true, Freq::Week => d.weekday() == s.weekday(), Freq::Month => d.day() == s.day(), Freq::Year => d.day() == s.day() && (!self.months.is_empty() || d.month() == s.month()) }
    }
    /// Starts from the first one on, up to `to`.
    pub fn expand(&self, start: NaiveDateTime, to: NaiveDateTime, limit: usize) -> Vec<NaiveDateTime> {
        let s = start.date(); let to = self.end.map_or(to, |e| e.min(to)); let mut out = vec![];
        let first = match self.freq { Freq::Year => NaiveDate::from_ymd_opt(s.year(), 1, 1), Freq::Month => s.with_day(1), Freq::Week => s.checked_sub_days(Days::new(s.weekday().days_since(self.start).into())), Freq::Day => Some(s) };
        let Some(first) = first else { return out };
        let step = |n: u32| { let n = n.checked_mul(self.every)?; match self.freq { Freq::Year => first.checked_add_months(Months::new(n.checked_mul(12)?)), Freq::Month => first.checked_add_months(Months::new(n)), Freq::Week => first.checked_add_days(Days::new(n as u64 * 7)), Freq::Day => first.checked_add_days(Days::new(n.into())) } };
        for n in 0..40_000 {
            let Some(a) = step(n) else { break }; if a.and_time(NaiveTime::MIN) > to { break; }
            let z = match self.freq { Freq::Year => a.checked_add_months(Months::new(12)), Freq::Month => a.checked_add_months(Months::new(1)), Freq::Week => a.checked_add_days(Days::new(7)), Freq::Day => a.succ_opt() }; let Some(z) = z else { break };
            let or = |l: &[u32], d: u32| if l.is_empty() { vec![d] } else { l.to_vec() }; use chrono::Timelike;
            let mut set: Vec<NaiveDateTime> = a.iter_days().take_while(|d| *d < z).filter(|d| self.fits(*d, s)).flat_map(|d| or(&self.hours, start.hour()).into_iter().flat_map(move |h| or(&self.minutes, start.minute()).into_iter().filter_map(move |m| d.and_hms_opt(h, m, start.second())))).collect();
            set.sort();
            if !self.pos.is_empty() { let len = set.len() as i32; let keep: Vec<i32> = self.pos.iter().map(|p| if *p < 0 { len + p } else { p - 1 }).collect(); let mut i = -1; set.retain(|_| { i += 1; keep.contains(&i) }); }
            for t in set { if t < start { continue; }
            if t > to || self.count.is_some_and(|c| out.len() >= c) || out.len() >= limit { return out; } out.push(t); }
        }
        out
    }
}

#[derive(Default)] struct Raw { props: Vec<Prop> }
impl Raw {
    fn get(&self, k: &str) -> Option<&Prop> { self.props.iter().find(|p| p.name == k) }
    fn text(&self, k: &str) -> String { self.get(k).map(Prop::text).unwrap_or_default() }
    fn all<'a>(&'a self, k: &'a str) -> impl Iterator<Item = &'a Prop> { self.props.iter().filter(move |p| p.name == k) }
}
struct Event { uid: String, start: Stamp, len: TimeDelta, raw: Raw, rid: Option<Stamp> }
fn mail(s: &str) -> String { let s = s.trim(); s.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map_or(s, |_| &s[7..]).to_lowercase() }

/// Everything that happens inside the window. Fails only when it isn't a calendar at all; an event that can't be read is left out.
pub fn read(text: &str, w: &Window) -> Result<Feed, String> {
    let lines = unfold(text); if !lines.iter().take(20).any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCALENDAR")) { return Err("That isn't a calendar file".into()); }
    let mut feed = Feed::default(); let mut zones = Zones { names: HashMap::new(), own: vec![], home: w.home }; let mut raws: Vec<Raw> = vec![];
    let mut at: Vec<String> = vec![]; let mut tz: (String, Own) = Default::default(); let mut part = Raw::default();
    for p in lines.iter().filter_map(|l| prop(l)) {
        let v = p.value.trim().to_uppercase();
        match p.name.as_str() {
            "BEGIN" => { if matches!(v.as_str(), "VEVENT" | "STANDARD" | "DAYLIGHT") { part = Raw::default(); }
                if v == "VTIMEZONE" { tz = Default::default(); } at.push(v); }
            "END" => { at.pop(); match v.as_str() {
                "VEVENT" => raws.push(std::mem::take(&mut part)),
                "STANDARD" | "DAYLIGHT" => { let off = part.text("TZOFFSETTO"); let n = |r: std::ops::Range<usize>| off.get(r).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0); let secs = (n(1..3) * 3600 + n(3..5) * 60) * if off.starts_with('-') { -1 } else { 1 };
                    if let Some(s) = part.get("DTSTART").and_then(|p| number(p.value.trim())) { let mut r = part.get("RRULE").and_then(|p| Rule::parse(&p.value)); if let Some(r) = &mut r { r.end_in(&Zones { names: HashMap::new(), own: vec![], home: w.home }, Zone::Utc); } tz.1.push((s, r, secs)); } }
                "VTIMEZONE" => { let (n, o) = std::mem::take(&mut tz); if !o.is_empty() { zones.names.insert(n, zones.own.len()); zones.own.push(o); } }
                _ => {}
            } }
            _ => match at.last().map(String::as_str) {
                Some("VEVENT" | "STANDARD" | "DAYLIGHT") => part.props.push(p),
                Some("VTIMEZONE") if p.name == "TZID" => tz.0 = p.value.trim().to_string(),
                Some("VCALENDAR") if p.name == "X-WR-CALNAME" => feed.name = p.text(),
                _ => {}
            }
        }
    }
    let mut events: Vec<Event> = raws.into_iter().filter_map(|raw| {
        let p = raw.get("DTSTART")?; let start = stamp(p, &p.value, &zones)?;
        let len = match raw.get("DTEND").and_then(|p| stamp(p, &p.value, &zones)) { Some(e) if start.day => e.at - start.at, Some(e) => zones.utc(e.zone, e.at) - zones.utc(start.zone, start.at), None => raw.get("DURATION").and_then(|p| duration(p.value.trim())).unwrap_or(if start.day { TimeDelta::days(1) } else { TimeDelta::zero() }) };
        let rid = raw.get("RECURRENCE-ID").and_then(|p| stamp(p, &p.value, &zones)); let uid = raw.text("UID");
        Some(Event { uid: if uid.is_empty() { format!("{}-{}", raw.text("SUMMARY"), p.value.trim()) } else { uid }, start, len: len.max(TimeDelta::zero()), rid, raw })
    }).collect();
    // The same event twice: the later revision counts.
    events.sort_by_key(|e| std::cmp::Reverse(e.raw.text("SEQUENCE").parse::<i64>().unwrap_or(0)));
    let mark = |s: &Stamp| if s.day { s.at.format("%Y%m%d").to_string() } else { zones.utc(s.zone, s.at).format("%Y%m%dT%H%M%SZ").to_string() };
    let changed: HashSet<(String, String)> = events.iter().filter_map(|e| Some((e.uid.clone(), mark(e.rid.as_ref()?)))).collect();
    let mut seen = HashSet::new(); let mut found = vec![];
    for e in &events {
        let own = e.rid.as_ref().map(&mark);
        if !seen.insert((e.uid.clone(), own.clone())) || e.raw.text("STATUS").eq_ignore_ascii_case("CANCELLED") { continue; }
        let z = e.start.zone; let mut starts = vec![e.start.at];
        if own.is_none() {
            let dates = |k: &'static str| -> Vec<Stamp> { e.raw.all(k).flat_map(|p| p.value.split(',').filter_map(|v| stamp(p, v.split('/').next()?, &zones)).collect::<Vec<_>>()).collect() };
            let to = zones.local(z, w.to);
            if let Some(mut r) = e.raw.get("RRULE").and_then(|p| Rule::parse(&p.value)) { r.end_in(&zones, z); starts = r.expand(e.start.at, to, 20_000); }
            for r in dates("RDATE") { starts.push(if r.day { r.at } else { zones.local(z, zones.utc(r.zone, r.at)) }); }
            let out = dates("EXDATE"); let gone: HashSet<String> = out.iter().map(&mark).collect(); let days: HashSet<NaiveDate> = out.iter().filter(|s| s.day).map(|s| s.at.date()).collect();
            starts.sort(); starts.dedup();
            starts.retain(|t| { let k = mark(&Stamp { at: *t, ..e.start }); !gone.contains(&k) && !days.contains(&t.date()) && !changed.contains(&(e.uid.clone(), k)) });
        }
        let attendees: Vec<Attendee> = e.raw.all("ATTENDEE").take(200).map(|p| Attendee { email: mail(&p.value), name: p.param("CN").to_string(), answer: match p.param("PARTSTAT").to_uppercase().as_str() { "ACCEPTED" => "accepted", "TENTATIVE" => "tentative", "DECLINED" => "declined", _ => "waiting" } }).collect();
        let busy = e.raw.text("X-MICROSOFT-CDO-BUSYSTATUS").to_uppercase(); let organizer = e.raw.get("ORGANIZER").map(|p| mail(&p.value)).unwrap_or_default();
        let maybe = e.raw.text("STATUS").eq_ignore_ascii_case("TENTATIVE") || busy == "TENTATIVE";
        let answer = attendees.iter().find(|a| w.me.contains(&a.email)).map(|a| if w.me.contains(&organizer) { "accepted" } else { a.answer }).unwrap_or(if maybe { "tentative" } else { "accepted" });
        for t in starts {
            let s = Stamp { at: t, ..e.start };
            let (start, end, days) = if e.start.day { let last = (t + e.len).date().pred_opt().unwrap_or(t.date()).max(t.date()); (local(w.home, t), local(w.home, last.and_time(NaiveTime::MIN) + TimeDelta::days(1)), Some((t.date(), last))) } else { let a = zones.utc(z, t); (a, a + e.len, None) };
            if start >= w.to || end < w.from || end == w.from && end > start { continue; }
            found.push(Occurrence { key: format!("{}@{}", e.uid, own.clone().unwrap_or_else(|| mark(&s))), title: e.raw.text("SUMMARY"), start, end, days, location: e.raw.text("LOCATION"), url: e.raw.text("URL"), organizer: organizer.clone(), attendees: attendees.clone(), answer,
                free: e.raw.text("TRANSP").eq_ignore_ascii_case("TRANSPARENT") || busy == "FREE", private: matches!(e.raw.text("CLASS").to_uppercase().as_str(), "PRIVATE" | "CONFIDENTIAL") });
        }
    }
    found.sort_by(|a, b| (a.start, &a.key).cmp(&(b.start, &b.key))); feed.cut = found.len() > w.limit; found.truncate(w.limit); feed.events = found;
    Ok(feed)
}

/// The names Windows gives to time zones, as calendars from there carry them.
fn windows(name: &str) -> Option<Tz> {
    const W: &str = "Dateline=Etc/GMT+12|UTC-11=Etc/GMT+11|Aleutian=America/Adak|Hawaiian=Pacific/Honolulu|Marquesas=Pacific/Marquesas|Alaskan=America/Anchorage|Pacific Standard Time (Mexico)=America/Tijuana|Pacific=America/Los_Angeles|US Mountain=America/Phoenix|Mountain Standard Time (Mexico)=America/Mazatlan|Mountain=America/Denver|Yukon=America/Whitehorse|Central America=America/Guatemala|Central=America/Chicago|Easter Island=Pacific/Easter|Central Standard Time (Mexico)=America/Mexico_City|Canada Central=America/Regina|SA Pacific=America/Bogota|Eastern Standard Time (Mexico)=America/Cancun|Eastern=America/New_York|Haiti=America/Port-au-Prince|Cuba=America/Havana|US Eastern=America/Indiana/Indianapolis|Turks And Caicos=America/Grand_Turk|Paraguay=America/Asuncion|Atlantic=America/Halifax|Venezuela=America/Caracas|Central Brazilian=America/Cuiaba|SA Western=America/La_Paz|Pacific SA=America/Santiago|Newfoundland=America/St_Johns|E. South America=America/Sao_Paulo|SA Eastern=America/Cayenne|Argentina=America/Argentina/Buenos_Aires|Greenland=America/Nuuk|Montevideo=America/Montevideo|Bahia=America/Bahia|Azores=Atlantic/Azores|Cape Verde=Atlantic/Cape_Verde|UTC=UTC|GMT=Europe/London|Greenwich=Atlantic/Reykjavik|Morocco=Africa/Casablanca|W. Europe=Europe/Berlin|Central Europe=Europe/Budapest|Romance=Europe/Paris|Central European=Europe/Warsaw|W. Central Africa=Africa/Lagos|Jordan=Asia/Amman|GTB=Europe/Bucharest|Middle East=Asia/Beirut|Egypt=Africa/Cairo|E. Europe=Europe/Chisinau|Syria=Asia/Damascus|West Bank=Asia/Hebron|South Africa=Africa/Johannesburg|FLE=Europe/Kyiv|Israel=Asia/Jerusalem|South Sudan=Africa/Juba|Kaliningrad=Europe/Kaliningrad|Sudan=Africa/Khartoum|Libya=Africa/Tripoli|Namibia=Africa/Windhoek|Arabic=Asia/Baghdad|Turkey=Europe/Istanbul|Arab=Asia/Riyadh|Belarus=Europe/Minsk|Russian=Europe/Moscow|E. Africa=Africa/Nairobi|Iran=Asia/Tehran|Arabian=Asia/Dubai|Azerbaijan=Asia/Baku|Russia Time Zone 3=Europe/Samara|Mauritius=Indian/Mauritius|Georgian=Asia/Tbilisi|Caucasus=Asia/Yerevan|Afghanistan=Asia/Kabul|West Asia=Asia/Tashkent|Ekaterinburg=Asia/Yekaterinburg|Pakistan=Asia/Karachi|Qyzylorda=Asia/Qyzylorda|India=Asia/Kolkata|Sri Lanka=Asia/Colombo|Nepal=Asia/Kathmandu|Central Asia=Asia/Almaty|Bangladesh=Asia/Dhaka|Omsk=Asia/Omsk|Myanmar=Asia/Yangon|SE Asia=Asia/Bangkok|N. Central Asia=Asia/Novosibirsk|North Asia=Asia/Krasnoyarsk|China=Asia/Shanghai|North Asia East=Asia/Irkutsk|Singapore=Asia/Singapore|W. Australia=Australia/Perth|Taipei=Asia/Taipei|Ulaanbaatar=Asia/Ulaanbaatar|Tokyo=Asia/Tokyo|North Korea=Asia/Pyongyang|Korea=Asia/Seoul|Yakutsk=Asia/Yakutsk|Cen. Australia=Australia/Adelaide|AUS Central=Australia/Darwin|E. Australia=Australia/Brisbane|AUS Eastern=Australia/Sydney|West Pacific=Pacific/Port_Moresby|Tasmania=Australia/Hobart|Vladivostok=Asia/Vladivostok|Lord Howe=Australia/Lord_Howe|Russia Time Zone 10=Asia/Srednekolymsk|Magadan=Asia/Magadan|Norfolk=Pacific/Norfolk|Sakhalin=Asia/Sakhalin|Central Pacific=Pacific/Guadalcanal|Russia Time Zone 11=Asia/Kamchatka|New Zealand=Pacific/Auckland|Fiji=Pacific/Fiji|Chatham Islands=Pacific/Chatham|Tonga=Pacific/Tongatapu|Samoa=Pacific/Apia|Line Islands=Pacific/Kiritimati";
    let short = name.trim().trim_end_matches(" Standard Time").trim_end_matches(" Daylight Time");
    W.split('|').filter_map(|e| e.split_once('=')).find(|(k, _)| *k == name.trim() || *k == short).and_then(|(_, v)| v.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> DateTime<Utc> { format!("{s}:00Z").parse().unwrap() }
    fn cal(events: &str) -> String { format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}\r\nEND:VCALENDAR\r\n", events.trim().replace('\n', "\r\n")) }
    fn get(events: &str, from: &str, to: &str) -> Vec<Occurrence> { read(&cal(events), &Window { from: at(from), to: at(to), home: chrono_tz::Europe::Berlin, me: &["me@x.test".into()], limit: 1000 }).unwrap().events }
    fn starts(events: &str, from: &str, to: &str) -> Vec<String> { get(events, from, to).iter().map(|o| o.start.format("%m-%dT%H:%M").to_string()).collect() }

    #[test] fn a_weekly_call_keeps_its_wall_clock_time_over_daylight_saving() {
        let e = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Europe/Berlin:20260319T090000\nDTEND;TZID=Europe/Berlin:20260319T100000\nRRULE:FREQ=WEEKLY;COUNT=3\nSUMMARY:Sync\\, weekly\nEND:VEVENT";
        let v = get(e, "2026-03-01T00:00", "2026-05-01T00:00");
        assert_eq!(v.iter().map(|o| o.start).collect::<Vec<_>>(), [at("2026-03-19T08:00"), at("2026-03-26T08:00"), at("2026-04-02T07:00")]);
        assert_eq!((v[0].title.as_str(), v[0].key.as_str(), (v[2].end - v[2].start).num_minutes()), ("Sync, weekly", "a@20260319T080000Z", 60));
    }
    #[test] fn exceptions_move_and_drop_single_occurrences() {
        let e = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=W. Europe Standard Time:20260601T090000\nDURATION:PT30M\nRRULE:FREQ=DAILY;UNTIL=20260605T070000Z\nEXDATE;TZID=W. Europe Standard Time:20260602T090000\nSUMMARY:Stand-up\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID;TZID=W. Europe Standard Time:20260603T090000\nDTSTART;TZID=W. Europe Standard Time:20260603T150000\nDURATION:PT30M\nSUMMARY:Stand-up\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260604T070000Z\nDTSTART:20260604T070000Z\nSTATUS:CANCELLED\nEND:VEVENT";
        assert_eq!(starts(e, "2026-05-01T00:00", "2026-07-01T00:00"), ["06-01T07:00", "06-03T13:00", "06-05T07:00"]);
        assert_eq!(get(e, "2026-05-01T00:00", "2026-07-01T00:00")[1].key, "a@20260603T070000Z");
    }
    #[test] fn rules_people_use() {
        let r = |rule: &str, start: &str, to: &str| -> Vec<String> { Rule::parse(rule).unwrap().expand(start.parse().unwrap(), to.parse().unwrap(), 100).iter().map(|d| d.format("%Y-%m-%d").to_string()).collect() };
        assert_eq!(r("FREQ=MONTHLY;BYDAY=-1FR", "2026-01-30T09:00:00", "2026-04-30T23:00:00"), ["2026-01-30", "2026-02-27", "2026-03-27", "2026-04-24"]);
        assert_eq!(r("FREQ=MONTHLY;BYMONTHDAY=31", "2026-01-31T09:00:00", "2026-06-01T00:00:00"), ["2026-01-31", "2026-03-31", "2026-05-31"]);
        assert_eq!(r("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", "2026-01-30T09:00:00", "2026-03-31T10:00:00"), ["2026-01-30", "2026-02-27", "2026-03-31"]);
        assert_eq!(r("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", "2025-11-27T09:00:00", "2027-12-31T00:00:00"), ["2025-11-27", "2026-11-26", "2027-11-25"]);
        assert_eq!(r("FREQ=YEARLY", "2024-02-29T09:00:00", "2029-01-01T00:00:00"), ["2024-02-29", "2028-02-29"]);
        assert_eq!(r("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=TU,SU", "1997-08-05T09:00:00", "1997-09-01T00:00:00"), ["1997-08-05", "1997-08-17", "1997-08-19", "1997-08-31"]);
        assert!(Rule::parse("FREQ=HOURLY").is_none());
    }
    #[test] fn whole_days_answers_and_privacy() {
        let e = "BEGIN:VEVENT\nUID:a\nDTSTART;VALUE=DATE:20260601\nDTEND;VALUE=DATE:20260604\nSUMMARY:Fair\nTRANSP:TRANSPARENT\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20260601T100000Z\nDTEND:20260601T110000Z\nCLASS:PRIVATE\nORGANIZER:mailto:Boss@x.test\nATTENDEE;CN=\"Me: here\";PARTSTAT=DECLINED:MAILTO:me@x.test\nATTENDEE;PARTSTAT=ACCEPTED:mailto:eve@client.t\n est\nBEGIN:VALARM\nDESCRIPTION:Ring\nDURATION:PT5M\nEND:VALARM\nEND:VEVENT";
        let v = get(e, "2026-06-01T00:00", "2026-06-10T00:00"); assert_eq!(v[0].days, Some(("2026-06-01".parse().unwrap(), "2026-06-03".parse().unwrap()))); assert!(v[0].free);
        assert_eq!((v[1].answer, v[1].private, v[1].attendees[1].email.as_str(), v[1].attendees[0].name.as_str()), ("declined", true, "eve@client.test", "Me: here"));
        assert!(get(e, "2026-06-04T00:00", "2026-06-10T00:00").is_empty());
    }
    #[test] fn a_zone_only_the_file_knows() {
        let e = "BEGIN:VTIMEZONE\nTZID:Office\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:a\nDTSTART;TZID=Office:20260701T090000\nDTEND;TZID=Office:20260701T100000\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART;TZID=Office:20260201T090000\nDTEND;TZID=Office:20260201T100000\nEND:VEVENT";
        assert_eq!(starts(e, "2026-01-01T00:00", "2026-12-01T00:00"), ["02-01T08:00", "07-01T07:00"]);
    }
    #[test] fn nonsense_is_refused_and_broken_events_are_left_out() {
        assert!(read("<html>", &Window { from: at("2026-01-01T00:00"), to: at("2026-02-01T00:00"), home: Tz::UTC, me: &[], limit: 5 }).is_err());
        assert_eq!(starts("BEGIN:VEVENT\nUID:x\nDTSTART:2026\nEND:VEVENT\nBEGIN:VEVENT\nUID:y\nDTSTART:20260105T100000Z\nRRULE:FREQ=DAILY;INTERVAL=0\nEND:VEVENT", "2026-01-01T00:00", "2026-02-01T00:00"), ["01-05T10:00"]);
        // The hour that doesn't exist on the night the clocks go forward.
        assert_eq!(local(chrono_tz::Europe::Berlin, "2026-03-29T02:30:00".parse().unwrap()), at("2026-03-29T01:30"));
    }
}
