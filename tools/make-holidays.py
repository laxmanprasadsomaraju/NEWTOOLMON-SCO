#!/usr/bin/env python3
"""Writes crates/server/data/holidays.json: public holidays per country and region, as rules where a rule fits and as
dates where none does. Source: the MIT-licensed `holidays` package (pip install holidays python-dateutil).
Usage: python3 tools/make-holidays.py [first year] [last year]"""
import json, subprocess, sys
from collections import defaultdict
from datetime import date, timedelta
import holidays
from dateutil.easter import EASTER_ORTHODOX, easter

FIRST, LAST = int(sys.argv[1]) if len(sys.argv) > 1 else 2024, int(sys.argv[2]) if len(sys.argv) > 2 else 2036
YEARS = range(FIRST, LAST + 1)

def rule(days):
    """`MM-DD`, `E+n` (Easter), `O+n` (Orthodox Easter), `MM#n.w` (nth ISO weekday, -1 = last), or None."""
    if [d.year for d in days] != list(YEARS): return None
    one = lambda f: f(days[0]) if len({f(d) for d in days}) == 1 else None
    if s := one(lambda d: d.strftime("%m-%d")): return s
    for mark, how in (("E", 3), ("O", EASTER_ORTHODOX)):
        n = one(lambda d: (d - easter(d.year, how)).days)
        if n is not None: return f"{mark}{n:+d}"
    if s := one(lambda d: f"{d:%m}#{(d.day - 1) // 7 + 1}.{d.isoweekday()}"): return s
    return one(lambda d: f"{d:%m}#-1.{d.isoweekday()}" if (d + timedelta(7)).month != d.month else "") or None

def days_of(code, region):
    cls = holidays.country_holidays(code, subdiv=region, years=2026).__class__
    langs = getattr(cls, "supported_languages", ()) or (); lang = next((l for l in ("en_US", "en_GB", "en") if l in langs), None)
    h = holidays.country_holidays(code, subdiv=region, years=YEARS, language=lang, observed=True)
    return {(n.strip(), d) for d, names in h.items() for n in names.split(";")}

out, names = {}, {}
for code, regions in sorted(holidays.list_supported_countries(include_aliases=False).items()):
    cls = holidays.country_holidays(code).__class__; sets = {"": days_of(code, None), **{r: days_of(code, r) for r in regions}}
    at = defaultdict(set)
    for r, s in sets.items():
        for n, d in s: at[(n.replace(" (estimated)", ""), d)].add(r)
    groups = defaultdict(list)
    for (n, d), rs in at.items(): groups[(n, tuple(sorted(rs)))].append(d)
    rows = []
    for (n, rs), ds in groups.items():
        ds.sort(); per = defaultdict(list)
        for d in ds: per[d.year].append(d)
        fit = rule(ds) if all(len(v) == 1 for v in per.values()) else None
        where = [] if len(rs) == len(sets) else ["-" if r == "" else r for r in rs]
        rows.append([n, fit or " ".join(d.strftime("%y%m%d") for d in ds)] + ([" ".join(where)] if where else []))
    if not rows: continue
    alias = {v: k for k, v in (getattr(cls, "subdivisions_aliases", {}) or {}).items()}
    out[code] = {"r": {r: alias.get(r, r) for r in regions}, "d": sorted(rows, key=lambda x: (x[1], x[0]))}
js = "const d=new Intl.DisplayNames('en',{type:'region'});console.log(JSON.stringify(Object.fromEntries(process.argv[1].split(',').map(c=>[c,d.of(c)]))))"
names = json.loads(subprocess.check_output(["node", "-e", js, ",".join(out)]))
with open("crates/server/data/holidays.json", "w") as f:
    f.write('{"source":"Dates worked out with the holidays package, version %s. Copyright (c) Vacanza Team and individual contributors, (c) dr-prodigy, (c) ryanss. MIT License.","first":%d,"last":%d,"countries":{\n' % (holidays.__version__, FIRST, LAST))
    f.write(",\n".join(json.dumps(c) + ":" + json.dumps({"n": names[c], **v}, ensure_ascii=False, separators=(",", ":")) for c, v in out.items()) + "\n}}\n")
print(len(out), "countries")
