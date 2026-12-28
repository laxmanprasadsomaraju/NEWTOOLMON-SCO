//! What each function of a formula does, takes and gives, for the list beside the formula box, for completion and for agents.
//! A slot is `name:kind`, `?` when it can be left out, `*` when it can come again. Boards and reports read the same table.
use serde_json::{Value, json};

/// Name, group, what it gives, slots, what it does, an example.
pub const HELP: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("SUM", "Totals", "number", "value:number*", "Adds up a field over all records of a group. With several values it adds those of one record.", "SUM({minutes})"),
    ("AVG", "Totals", "number", "value:number*", "The average. Records without a value don't count.", "AVG({value})"),
    ("COUNT_RECORDS", "Totals", "number", "", "How many records there are.", "COUNT_RECORDS()"),
    ("COUNT", "Totals", "number", "value:any*", "How many records have this filled in.", "COUNT({due_date})"),
    ("COUNT_DISTINCT", "Totals", "number", "value:any*", "How many different values there are, such as how many different clients.", "COUNT_DISTINCT({company_id})"),
    ("MIN", "Totals", "any", "value:number*", "The lowest number or the first date.", "MIN({start_date})"),
    ("MAX", "Totals", "any", "value:number*", "The highest number or the last date.", "MAX({due_date})"),
    ("MEDIAN", "Totals", "number", "value:number*", "The middle value: half are lower, half are higher.", "MEDIAN({value})"),
    ("SUMIF", "Totals", "number", "condition:yes_no, value:number", "Adds up only the records that meet a condition.", "SUMIF({billable}, {minutes})"),
    ("COUNTIF", "Totals", "number", "condition:yes_no*", "Counts the records that meet a condition.", "COUNTIF({status} = \"Won\")"),
    ("AVGIF", "Totals", "number", "condition:yes_no, value:number", "The average of the records that meet a condition.", "AVGIF({status} = \"Won\", {value})"),
    ("IF", "Logic", "any", "condition:yes_no, then:any, else:any?", "One answer when the condition holds, another when it doesn't.", "IF({due_date} < TODAY(), \"Late\", \"On time\")"),
    ("IFS", "Logic", "any", "condition:yes_no, then:any*", "The answer of the first condition that holds. A last value alone is the answer when none does.", "IFS({value} > 10000, \"Large\", {value} > 1000, \"Medium\", \"Small\")"),
    ("SWITCH", "Logic", "any", "value:any, case:any, then:any*", "Compares a value with several cases and gives the answer of the one that fits.", "SWITCH({status}, \"Won\", 1, \"Lost\", 0)"),
    ("AND", "Logic", "yes_no", "condition:yes_no*", "Yes when all conditions hold.", "AND({billable}, {minutes} > 60)"),
    ("OR", "Logic", "yes_no", "condition:yes_no*", "Yes when at least one condition holds.", "OR({status} = \"Won\", {status} = \"Lost\")"),
    ("NOT", "Logic", "yes_no", "condition:yes_no", "Turns yes into no and no into yes.", "NOT({billable})"),
    ("XOR", "Logic", "yes_no", "condition:yes_no*", "Yes when an odd number of conditions hold: of two, exactly one.", "XOR({a}, {b})"),
    ("ISBLANK", "Logic", "yes_no", "value:any", "Yes when nothing is filled in.", "ISBLANK({due_date})"),
    ("COALESCE", "Logic", "any", "value:any*", "The first value that is filled in.", "COALESCE({end_date}, TODAY())"),
    ("IFERROR", "Logic", "any", "value:any, instead:any", "Another value when the first can't be worked out, such as a division by zero.", "IFERROR({a} / {b}, 0)"),
    ("ISERROR", "Logic", "yes_no", "value:any", "Yes when a value can't be worked out.", "ISERROR({a} / {b})"),
    ("ISNUMBER", "Logic", "yes_no", "value:any", "Yes when the value is a number.", "ISNUMBER({value})"),
    ("TRUE", "Logic", "yes_no", "", "Yes.", "TRUE()"), ("FALSE", "Logic", "yes_no", "", "No.", "FALSE()"),
    ("TODAY", "Dates", "date", "", "Today, where your organisation is.", "TODAY()"),
    ("NOW", "Dates", "date", "", "Today with the time.", "NOW()"),
    ("DATE_DIFF", "Dates", "number", "from:date, to:date, unit:unit", "The time from one date to another in whole days, weeks, months, quarters or years, or in hours or minutes.", "DATE_DIFF({start_date}, {due_date}, \"days\")"),
    ("DAYS", "Dates", "number", "end:date, start:date", "Days from the start to the end.", "DAYS({due_date}, TODAY())"),
    ("WORKDAYS", "Dates", "number", "end:date, start:date", "Working days from the start to the end, both included.", "WORKDAYS({due_date}, {start_date})"),
    ("HOURS_DIFF", "Dates", "number", "end:date, start:date", "Hours from the start to the end.", "HOURS_DIFF({ends_at}, {starts_at})"),
    ("ADD_DAYS", "Dates", "date", "date:date, days:number", "The date some days later.", "ADD_DAYS({due_date}, 14)"),
    ("ADD_WORKDAYS", "Dates", "date", "date:date, days:number", "The date some working days later.", "ADD_WORKDAYS({due_date}, 5)"),
    ("ADD_WEEKS", "Dates", "date", "date:date, weeks:number", "The date some weeks later.", "ADD_WEEKS({due_date}, 2)"),
    ("ADD_MONTHS", "Dates", "date", "date:date, months:number", "The date some months later. The last day of a month stays within the month.", "ADD_MONTHS({start_date}, 6)"),
    ("ADD_QUARTERS", "Dates", "date", "date:date, quarters:number", "The date some quarters later.", "ADD_QUARTERS({start_date}, 1)"),
    ("ADD_YEARS", "Dates", "date", "date:date, years:number", "The date some years later.", "ADD_YEARS({start_date}, 1)"),
    ("SUBTRACT_DAYS", "Dates", "date", "date:date, days:number", "The date some days earlier.", "SUBTRACT_DAYS({due_date}, 7)"),
    ("SUBTRACT_WEEKS", "Dates", "date", "date:date, weeks:number", "The date some weeks earlier.", "SUBTRACT_WEEKS({due_date}, 1)"),
    ("SUBTRACT_MONTHS", "Dates", "date", "date:date, months:number", "The date some months earlier.", "SUBTRACT_MONTHS({due_date}, 1)"),
    ("SUBTRACT_QUARTERS", "Dates", "date", "date:date, quarters:number", "The date some quarters earlier.", "SUBTRACT_QUARTERS({due_date}, 1)"),
    ("SUBTRACT_YEARS", "Dates", "date", "date:date, years:number", "The date some years earlier.", "SUBTRACT_YEARS({due_date}, 1)"),
    ("START_OF_WEEK", "Dates", "date", "date:date", "The first day of its week. Your organisation says which day a week starts on.", "START_OF_WEEK({date})"),
    ("END_OF_WEEK", "Dates", "date", "date:date", "The last day of its week.", "END_OF_WEEK({date})"),
    ("START_OF_MONTH", "Dates", "date", "date:date", "The first day of its month.", "START_OF_MONTH({date})"),
    ("END_OF_MONTH", "Dates", "date", "date:date", "The last day of its month.", "END_OF_MONTH({date})"),
    ("START_OF_QUARTER", "Dates", "date", "date:date", "The first day of its quarter.", "START_OF_QUARTER({date})"),
    ("END_OF_QUARTER", "Dates", "date", "date:date", "The last day of its quarter.", "END_OF_QUARTER({date})"),
    ("START_OF_YEAR", "Dates", "date", "date:date", "1 January of its year.", "START_OF_YEAR({date})"),
    ("END_OF_YEAR", "Dates", "date", "date:date", "31 December of its year.", "END_OF_YEAR({date})"),
    ("EOMONTH", "Dates", "date", "date:date, months:number?", "The last day of the month some months later.", "EOMONTH({date}, 1)"),
    ("YEAR", "Dates", "number", "date:date", "The year, such as 2026.", "YEAR({date})"), ("QUARTER", "Dates", "number", "date:date", "The quarter, 1 to 4.", "QUARTER({date})"),
    ("MONTH", "Dates", "number", "date:date", "The month, 1 to 12.", "MONTH({date})"), ("DAY", "Dates", "number", "date:date", "The day of the month.", "DAY({date})"),
    ("WEEKNUM", "Dates", "number", "date:date", "The number of the week in the year.", "WEEKNUM({date})"), ("WEEK_IN_MONTH", "Dates", "number", "date:date", "The number of the week in the month. The week with the first of the month is 1.", "WEEK_IN_MONTH({date})"),
    ("WEEKDAY", "Dates", "number", "date:date", "The day of the week, Monday is 1.", "WEEKDAY({date})"), ("DAY_NAME", "Dates", "text", "date:date", "The name of the day, such as Tuesday.", "DAY_NAME({date})"), ("MONTH_NAME", "Dates", "text", "date:date", "The name of the month, such as March.", "MONTH_NAME({date})"),
    ("HOUR", "Dates", "number", "time:date", "The hour of a time, 0 to 23.", "HOUR({starts_at})"), ("MINUTE", "Dates", "number", "time:date", "The minute of a time.", "MINUTE({starts_at})"),
    ("DATE", "Dates", "date", "year:number, month:number, day:number", "Makes a date from its parts.", "DATE(2026, 12, 31)"),
    ("FORMAT_DATE", "Dates", "text", "date:date, pattern:pattern?", "Writes a date the way you want it.", "FORMAT_DATE({date}, \"D MMMM YYYY\")"),
    ("ROUND", "Numbers", "number", "number:number, places:number?", "Rounds to some places after the point.", "ROUND({value}, 2)"), ("ROUNDUP", "Numbers", "number", "number:number, places:number?", "Rounds away from zero.", "ROUNDUP({hours}, 0)"), ("ROUNDDOWN", "Numbers", "number", "number:number, places:number?", "Rounds towards zero.", "ROUNDDOWN({hours}, 0)"),
    ("CEILING", "Numbers", "number", "number:number, step:number?", "Up to the next step.", "CEILING({minutes}, 15)"), ("FLOOR", "Numbers", "number", "number:number, step:number?", "Down to the step below.", "FLOOR({minutes}, 15)"),
    ("ABS", "Numbers", "number", "number:number", "Without its sign.", "ABS({difference})"), ("INT", "Numbers", "number", "number:number", "Down to a whole number.", "INT({value})"), ("TRUNC", "Numbers", "number", "number:number", "Leaves out what is after the point.", "TRUNC({value})"), ("SIGN", "Numbers", "number", "number:number", "1, 0 or -1.", "SIGN({value})"),
    ("PRODUCT", "Numbers", "number", "value:number*", "Multiplies values.", "PRODUCT({hours}, {rate})"), ("DIVIDE", "Numbers", "number", "number:number, by:number", "Divides. By zero gives no answer.", "DIVIDE({a}, {b})"), ("MULTIPLY", "Numbers", "number", "number:number, by:number", "Multiplies two numbers.", "MULTIPLY({hours}, {rate})"), ("MINUS", "Numbers", "number", "number:number, less:number", "Takes one number from another.", "MINUS({value}, {cost})"),
    ("MOD", "Numbers", "number", "number:number, by:number", "What is left after dividing.", "MOD({number}, 2)"), ("POWER", "Numbers", "number", "number:number, power:number", "A number to a power.", "POWER(1.05, {years})"), ("SQRT", "Numbers", "number", "number:number", "The square root.", "SQRT({value})"),
    ("EXP", "Numbers", "number", "number:number", "e to a power.", "EXP(1)"), ("LN", "Numbers", "number", "number:number", "The natural logarithm.", "LN({value})"), ("LOG", "Numbers", "number", "number:number, base:number?", "The logarithm, to the base 10 if you name none.", "LOG({value})"), ("NUMBER", "Numbers", "number", "text:text", "Reads a number out of text.", "NUMBER({code})"), ("VALUE", "Numbers", "number", "text:text", "The same as NUMBER.", "VALUE({code})"),
    ("JOIN", "Text", "text", "separator:text, value:text*", "Puts values together with something in between. Empty ones are left out.", "JOIN(\", \", {city}, {country})"), ("CONCAT", "Text", "text", "value:text*", "Puts values together.", "CONCAT({code}, \"-\", {name})"),
    ("LEFT", "Text", "text", "text:text, length:number?", "The first letters.", "LEFT({name}, 3)"), ("RIGHT", "Text", "text", "text:text, length:number?", "The last letters.", "RIGHT({code}, 4)"), ("MID", "Text", "text", "text:text, start:number, length:number", "Letters from the middle.", "MID({code}, 3, 2)"),
    ("LEN", "Text", "number", "text:text", "How many letters it has.", "LEN({name})"), ("SEARCH", "Text", "number", "find:text, text:text, start:number?", "The place where something stands in a text, 0 if it isn't there. Capitals don't matter.", "SEARCH(\"-\", {code})"), ("FIND", "Text", "number", "find:text, text:text, start:number?", "Like SEARCH, and capitals matter.", "FIND(\"A\", {code})"),
    ("UPPER", "Text", "text", "text:text", "In capitals.", "UPPER({code})"), ("LOWER", "Text", "text", "text:text", "In small letters.", "LOWER({email})"), ("PROPER", "Text", "text", "text:text", "Each word with a capital.", "PROPER({name})"), ("TRIM", "Text", "text", "text:text", "Without spaces that are too many.", "TRIM({name})"),
    ("SUBSTITUTE", "Text", "text", "text:text, find:text, instead:text", "Changes every place where something stands.", "SUBSTITUTE({name}, \"Ltd\", \"\")"), ("REPLACE", "Text", "text", "text:text, start:number, length:number, instead:text", "Changes the letters at a place.", "REPLACE({code}, 1, 2, \"XX\")"),
    ("CONTAINS", "Text", "yes_no", "text:any, find:text", "Yes when a text has something in it, or a list has that entry.", "CONTAINS({name}, \"test\")"), ("STARTSWITH", "Text", "yes_no", "text:text, find:text", "Yes when a text starts with something.", "STARTSWITH({code}, \"A\")"), ("ENDSWITH", "Text", "yes_no", "text:text, find:text", "Yes when a text ends with something.", "ENDSWITH({email}, \".org\")"), ("EXACT", "Text", "yes_no", "text:text, other:text", "Yes when both are the same, capitals too.", "EXACT({a}, {b})"),
    ("REPT", "Text", "text", "text:text, times:number", "Repeats a text.", "REPT(\"*\", {rating})"), ("TEXT", "Text", "text", "value:any, pattern:pattern?", "Writes a number or date as text.", "TEXT({value}, \"#,##0.00\")"),
];
/// Other names of a function, so the list shows each once.
pub const ALSO: &[(&str, &str)] = &[("AVERAGE", "AVG"), ("CONCATENATE", "CONCAT"), ("TEXTJOIN", "JOIN")];

/// `slots`: `[{name, kind, optional, repeats}]`; `insert` is what choosing it puts into the formula.
pub fn catalogue() -> Value {
    HELP.iter().map(|(name, group, gives, slots, does, example)| {
        let slots: Vec<Value> = slots.split(", ").filter(|s| !s.is_empty()).map(|s| { let bare = s.trim_end_matches(['?', '*']); let (n, k) = bare.split_once(':').unwrap_or((bare, "any")); json!({"name": n, "kind": k, "optional": s.ends_with('?'), "repeats": s.ends_with('*')}) }).collect();
        json!({"name": name, "group": group, "gives": gives, "slots": slots, "does": does, "example": example, "totals": *group == "Totals", "also": ALSO.iter().filter(|a| a.1 == *name).map(|a| a.0).collect::<Vec<_>>()})
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::{FUNCTIONS, Formula};
    #[test]
    fn every_function_is_explained() {
        for (n, lo, hi) in FUNCTIONS { if ALSO.iter().any(|a| a.0 == *n) { continue; } let h: Vec<_> = HELP.iter().filter(|h| h.0 == *n).collect(); assert_eq!(h.len(), 1, "{n}"); let slots: Vec<&str> = h[0].3.split(", ").filter(|s| !s.is_empty()).collect(); assert!(slots.len() <= *hi && slots.iter().filter(|s| !s.ends_with('?')).count() >= *lo, "{n}: its slots don't fit"); }
        for h in HELP { assert!(FUNCTIONS.iter().any(|f| f.0 == h.0), "{} doesn't exist", h.0); assert!(Formula::parse(h.5).is_ok(), "{}: {:?}", h.5, Formula::parse(h.5)); for s in h.3.split(", ").filter(|s| !s.is_empty()) { assert!(["any", "number", "text", "date", "yes_no", "unit", "pattern"].contains(&s.trim_end_matches(['?', '*']).split_once(':').unwrap().1), "{s}"); } }
    }
}
