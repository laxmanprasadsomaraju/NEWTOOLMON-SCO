import sys
def dec(enc, first=None):
    out=set()
    for a in range(0x81,0xff):
        if first and not first(a): continue
        for b in range(0x40,0xff):
            try:
                s=bytes([a,b]).decode(enc)
                if len(s)==1: out.add(ord(s))
            except Exception: pass
    return out
small=dec('gb2312')|dec('cp932',lambda a:a<0xf0)|dec('euc_kr')|dec('cp932',lambda a:a>=0xfa)|dec('big5',lambda a:a<=0xc6)
full=small|dec('big5')|dec('cp932')
han=lambda c:0x3400<=c<=0x9fff or 0xf900<=c<=0xfaff
print(sum(map(han,small)),sum(map(han,full)))
extra=set(range(0xac00,0xd7a4))|set(range(0x3000,0x3100))|set(range(0x3130,0x3190))|set(range(0xff00,0xfff0))|set(range(0x20,0x7f))|set(range(0x3100,0x3130))
for n,s in(('small',small),('full',full)):
    s={c for c in s|extra if c>=0x1100 or c<0x7f}
    open(n+'.txt','w').write(','.join('%04X'%c for c in sorted(s)))

# Usage: python3 subset-cjk.py   (writes small.txt)  then
#   pyftsubset NotoSansCJKsc-Regular.otf --unicodes-file=small.txt --layout-features=locl --no-desubroutinize --output-file=out.otf
# then store the character map as format 12: the reader Typst uses gets format 4 wrong for glyph ids above 32767:
#   f = TTFont('out.otf'); m = f.getBestCmap(); t = CmapSubtable.newSubtable(12)
#   t.platformID, t.platEncID, t.language, t.cmap = 3, 10, 0, m; f['cmap'].tables = [t]; f.save(...)
