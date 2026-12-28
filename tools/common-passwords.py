"""Makes crates/server/src/common-passwords.bin out of public lists of the most used passwords, most used first in each file.
Only fingerprints go in (the first 8 bytes of SHA-256, sorted): enough to recognise a password, and nobody's password lies about here.
Usage: python3 tools/common-passwords.py <list> [<list> ...]
Made from two lists in github.com/danielmiessler/SecLists (MIT licence): the 100,000 most used by the NCSC, and the first of xato's ten million."""
import hashlib, sys
MOST = 50_000
seen = {}
for f in sys.argv[1:]:
    for line in open(f, encoding='utf8', errors='ignore'):
        p = line.strip().lower().rstrip('!.?')
        # Shorter ones are refused anyway.
        if 9 <= len(p) and len(line.strip()) >= 10 and len(seen) < MOST: seen[hashlib.sha256(p.encode()).digest()[:8]] = 1
open('crates/server/src/common-passwords.bin', 'wb').write(b''.join(sorted(seen)))
print(len(seen), 'passwords')
