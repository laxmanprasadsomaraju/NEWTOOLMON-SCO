#!/usr/bin/env bash
# Holds the invoices we write against the official rules (EN 16931 and Peppol BIS Billing 3.0), and reads the official examples.
# Needs git, curl, unzip, Java and Python. Fetches the rules into a cache folder; nothing of them is kept in this repository.
set -euo pipefail
cd "$(dirname "$0")/.."; root=$PWD; c=${EINVOICE_CACHE:-$HOME/.cache/keystead-einvoice}; mkdir -p "$c"; cd "$c"
[ -d peppol ] || git clone -q --depth 1 https://github.com/OpenPEPPOL/peppol-bis-invoice-3 peppol
[ -d en ] || git clone -q --depth 1 https://github.com/ConnectingEurope/eInvoicing-EN16931 en
m=https://repo1.maven.org/maven2
for u in net/sf/saxon/Saxon-HE/12.5/Saxon-HE-12.5.jar org/xmlresolver/xmlresolver/5.2.2/xmlresolver-5.2.2.jar name/dmaus/schxslt/schxslt/1.10.1/schxslt-1.10.1.jar; do [ -f "$(basename $u)" ] || curl -sSfO "$m/$u"; done
[ -d sx ] || { mkdir sx; (cd sx && unzip -qo ../schxslt-1.10.1.jar); }
saxon() { java -cp Saxon-HE-12.5.jar:xmlresolver-5.2.2.jar net.sf.saxon.Transform "$@" 2> >(grep -v '^Picked up' >&2); }
[ -f peppol.xsl ] || saxon -s:peppol/rules/sch/PEPPOL-EN16931-UBL.sch -xsl:sx/xslt/2.0/pipeline-for-svrl.xsl -o:peppol.xsl
rm -rf in out; mkdir in out; cp en/ubl/examples/* en/cii/examples/* peppol/rules/examples/*.xml in/
(cd "$root" && EINVOICE_IN="$c/in" EINVOICE_OUT="$c/out" cargo test -q -p keystead-core --test einvoice_samples -- --nocapture | grep -E '^(OFF|ERR)' && exit 1 || true)
bad=0
for f in out/*.xml; do for x in en/ubl/xslt/EN16931-UBL-validation.xslt peppol.xsl; do
  saxon -s:"$f" -xsl:"$x" -o:r.svrl
  python3 -I - "$f" <<'P' || bad=1
import re,sys,html
s=open('r.svrl',encoding='utf-8').read(); fired=len(re.findall('<svrl:fired-rule',s)); wrong=0
if not fired: print(sys.argv[1],'no rule looked at it'); sys.exit(1)
for a in re.findall(r'<svrl:failed-assert.*?</svrl:failed-assert>',s,re.S):
    level=re.search(r'flag="(\w+)"',a); level=level[1] if level else 'fatal'; wrong+=level!='warning'
    print(sys.argv[1],level,html.unescape(re.sub(r'\s+',' ',re.sub('<[^>]+>','',a))).strip()[:220])
sys.exit(wrong>0)
P
done; done
[ $bad = 0 ] && echo "All $(ls out | wc -l) invoices keep the official rules" || exit 1
