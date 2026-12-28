/** Checks a formula while it is typed. The server has the last word; this catches typos before saving. */
const def = (s: string) => s.split('|').map((x) => { const m = x.trim().match(/^(\w+)\((.*?)\) (.+)$/)!; return [m[1]!, { args: m[2]!, help: m[3]! }] as const })
export type Fn = { args: string; help: string }
export const FUNCTION_GROUPS: { title: string; fns: (readonly [string, Fn])[] }[] = [
  { title: 'Logic', fns: def('IF(test, then, else) Picks one of two values|IFS(test, value, …) First value whose test is true|SWITCH(value, case, result, …, default) Picks by value|AND(a, b, …) True when all are true|OR(a, b, …) True when any is true|XOR(a, b) True when exactly one is true|NOT(a) The opposite|IFERROR(value, fallback) Fallback when a value fails|ISBLANK(value) True when blank|ISERROR(value) True when it fails|ISNUMBER(value) True for numbers|COALESCE(a, b, …) First value that is not blank') },
  { title: 'Numbers', fns: def('SUM(a, b, …) Adds|AVG(a, b, …) Mean|AVERAGE(a, b, …) Mean|MIN(a, b, …) Smallest|MAX(a, b, …) Largest|MEDIAN(a, b, …) Middle value|COUNT(a, b, …) How many numbers|PRODUCT(a, b, …) Multiplies|ROUND(n, decimals) Rounds|ROUNDUP(n, decimals) Rounds away from zero|ROUNDDOWN(n, decimals) Rounds towards zero|ABS(n) Drops the sign|CEILING(n) Next whole number|FLOOR(n) Previous whole number|INT(n) Whole part|TRUNC(n) Cuts decimals|MOD(a, b) Remainder|POWER(base, exponent) Raises to a power|SQRT(n) Square root|EXP(n) e to a power|LN(n) Natural log|LOG(n) Base-10 log|SIGN(n) -1, 0 or 1|COUNT_DISTINCT(a, b, …) How many different values|SUMIF(test, n, …) Adds where the test is true|COUNTIF(test, …) How many tests are true|AVGIF(test, n, …) Mean where the test is true|NUMBER(text) Text to number|DIVIDE(a, b) Divides|MULTIPLY(a, b) Multiplies|MINUS(a, b) Subtracts') },
  { title: 'Text', fns: def('CONCAT(a, b, …) Joins text|TEXTJOIN(separator, a, b, …) Joins with a separator|LEFT(text, n) First characters|RIGHT(text, n) Last characters|MID(text, start, n) Middle characters|LEN(text) Length|UPPER(text) Capitals|LOWER(text) Lower case|PROPER(text) Capitalises words|TRIM(text) Removes outer spaces|SUBSTITUTE(text, find, with) Replaces matches|REPLACE(text, start, n, with) Replaces by position|SEARCH(find, text) Position, any case|FIND(find, text) Position, exact case|CONTAINS(text, find) True when found|STARTSWITH(text, start) True when it starts so|ENDSWITH(text, end) True when it ends so|EXACT(a, b) True when identical|REPT(text, n) Repeats|TEXT(n, pattern) Number as text') },
  { title: 'Dates', fns: def('TODAY() Today|NOW() Now|DATE(y, m, d) Builds a date|DAYS(end, start) Days between|WORKDAYS(end, start) Working days between|HOURS_DIFF(end, start) Hours between|ADD_DAYS(date, n) Later by days|SUBTRACT_DAYS(date, n) Earlier by days|ADD_WEEKS(date, n) Later by weeks|ADD_MONTHS(date, n) Later by months|ADD_YEARS(date, n) Later by years|ADD_WORKDAYS(date, n) Later by working days|FORMAT_DATE(date, pattern) Date as text|YEAR(date) Year|QUARTER(date) Quarter|MONTH(date) Month number|DAY(date) Day of month|WEEKDAY(date) Day of week|WEEKNUM(date) Week number|HOUR(time) Hour|MINUTE(time) Minute|SUBTRACT_WEEKS(date, n) Earlier by weeks|SUBTRACT_MONTHS(date, n) Earlier by months|SUBTRACT_YEARS(date, n) Earlier by years|ADD_QUARTERS(date, n) Later by quarters|SUBTRACT_QUARTERS(date, n) Earlier by quarters|DATE_DIFF(from, to, unit) Difference in "days", "weeks", "months" and more|WEEK_IN_MONTH(date) Week of the month|DAY_NAME(date) Name of the day|MONTH_NAME(date) Name of the month|START_OF_QUARTER(date) Quarter start|START_OF_YEAR(date) Year start|END_OF_WEEK(date) Week end|END_OF_MONTH(date) Month end|END_OF_QUARTER(date) Quarter end|END_OF_YEAR(date) Year end|EOMONTH(date, n) Month end|START_OF_WEEK(date) Week start|START_OF_MONTH(date) Month start') },
]
export const FUNCTIONS = new Map(FUNCTION_GROUPS.flatMap((g) => g.fns))
export type Token = { t: 'num' | 'str' | 'ref' | 'fn' | 'word' | 'op' | '(' | ')' | ','; s: string; at: number }
export type Check = { ok: true } | { ok: false; message: string; at: number }
const OK: Check = { ok: true }, bad = (message: string, at: number): Check => ({ ok: false, message, at })
export function tokenize(src: string): Token[] | Check {
  const out: Token[] = []; let i = 0
  while (i < src.length) {
    const ch = src[i]!, rest = src.slice(i); let m: RegExpMatchArray | null
    if (/\s/.test(ch)) { i++; continue }
    if (ch === '{') { const e = src.indexOf('}', i); if (e < 0) return bad('This column reference is missing its closing }', i); out.push({ t: 'ref', s: src.slice(i + 1, e).trim(), at: i }); i = e + 1; continue }
    if (ch === '"' || ch === "'") { let j = i + 1; while (j < src.length && src[j] !== ch) j += src[j] === '\\' ? 2 : 1; if (j >= src.length) return bad('This text is missing its closing quote', i); out.push({ t: 'str', s: src.slice(i, j + 1), at: i }); i = j + 1; continue }
    if (ch === '(' || ch === ')' || ch === ',') { out.push({ t: ch, s: ch, at: i }); i++; continue }
    if ((m = rest.match(/^(\d+\.?\d*|\.\d+)/))) out.push({ t: 'num', s: m[0], at: i })
    else if ((m = rest.match(/^[A-Za-z_][A-Za-z0-9_]*/))) out.push({ t: /^\s*\(/.test(rest.slice(m[0].length)) ? 'fn' : 'word', s: m[0], at: i })
    else if ((m = rest.match(/^(<=|>=|<>|!=|==|&&|\|\||[-+*/%^&=<>])/))) out.push({ t: 'op', s: m[0], at: i })
    else return bad(`“${ch}” doesn't belong here`, i)
    i += m[0].length
  }
  return out
}
/** Recursive descent; reports where and why the first problem is. Timeline parts are written `{plan#Start}`. */
export function checkFormula(src: string, columns: { key: string; name: string }[]): Check {
  const toks = tokenize(src); if (!Array.isArray(toks)) return toks
  if (!toks.length) return bad('Write a formula, for example {hours} * 85', 0)
  const known = (ref: string) => { const r = ref.replace(/#(Start|End|Days)$/i, '').toLowerCase(); return columns.some((c) => c.key === r || c.name.toLowerCase() === r) }
  let p = 0; const peek = () => toks[p]
  const expr = (): Check => { let r = unary(); while (r.ok && peek()?.t === 'op') { p++; r = unary() } return r }
  const unary = (): Check => { while (peek()?.t === 'op' && /^[-+]$/.test(peek()!.s)) p++; return atom() }
  const atom = (): Check => {
    const k = toks[p++]; if (!k) return bad('Something is missing at the end', src.length)
    switch (k.t) {
      case 'num': case 'str': return OK
      case 'ref': return known(k.s) ? OK : bad(`There is no column called “${k.s}”`, k.at)
      case 'word': return /^(true|false|null)$/i.test(k.s) ? OK : known(k.s) ? bad(`Put braces around the column: {${k.s}}`, k.at) : bad(`“${k.s}” isn't a function or column`, k.at)
      case '(': { const r = expr(); return !r.ok ? r : toks[p++]?.t === ')' ? OK : bad('This bracket is never closed', k.at) }
      case 'fn': {
        if (!FUNCTIONS.has(k.s.toUpperCase())) return bad(`There is no function called ${k.s}`, k.at)
        p++; if (peek()?.t === ')') { p++; return OK }
        for (;;) { const r = expr(); if (!r.ok) return r; const n = toks[p++]; if (n?.t === ')') return OK; if (n?.t !== ',') return n ? bad('Expected a comma or closing bracket', n.at) : bad(`${k.s} is missing its closing bracket`, k.at) }
      }
      default: return bad(`“${k.s}” isn't expected here`, k.at)
    }
  }
  const r = expr(); return r.ok && p < toks.length ? bad(`“${toks[p]!.s}” isn't expected here`, toks[p]!.at) : r
}
