# Signing and privacy rules around the world

What the law asks of software like this, and what Keystead does about it. **This is engineering guidance, not legal advice.**
Running Keystead does not make an organisation compliant, and nothing in the product may say so. Checked 2026-12-23.
Basis: **T** = statute or regulator text read · **O** = official summary read · **S** = secondary source only · **?** = not confirmed. Anything but T needs a lawyer's eyes before it is relied on.

## The common shape
Nearly every law has the same two tiers, so the product has one model instead of one per country:
1. A plain electronic signature counts, or at least can't be refused only for being electronic. It is worth as much as its evidence: who, what, when, intent, unchanged since.
2. A stronger tier, tied to a certificate from an approved provider, is treated like a handwritten signature or presumed genuine. **Software can't grant itself this tier**; it has to hand the document to such a provider.
A short list of documents stays outside: wills, family matters, land, some guarantees and negotiable instruments.

| Place | Plain signature | Stronger tier | Outside / needs form | Basis |
|---|---|---|---|---|
| EU — eIDAS 910/2014, amended 2024/1183 | Art 25(1) not refused for being electronic | Art 26 advanced: linked to and identifying the signer, sole control, changes detectable. Qualified = advanced + qualified certificate + qualified device (Art 3(12)); equals handwritten (Art 25(2)). Free wallet-based qualified signing for people (Art 5a(5)(g)) | national law | T from the UK copy of Arts 3, 25, 26, 28, 32; 5a from a transcription; other 2024 changes ? |
| UK — ECA 2000 s7, retained eIDAS | admissible as to authenticity and integrity | as eIDAS | deeds need a witness physically present; wills; registered land | T, O |
| US — ESIGN 15 USC 7001–7003 | 7001(a) | none; two factors and meaning of signature for FDA records (21 CFR 11.50, 11.70, 11.200) | 7003: wills, family law, most UCC, court papers, notices of utility cut-off, foreclosure, insurance cancellation, recalls | T |
| US states — UETA; New York ESRA | s7, only if the parties agreed to deal electronically (s5) | – | state lists | S |
| India — IT Act 2000 | contracts formed electronically stand (s10A) | s3A/s5: techniques in the Second Schedule, i.e. certificates from a licensed authority, including Aadhaar-based eSign | First Schedule: negotiable instruments except cheques, powers of attorney, trusts, wills, land. Later amendments ?; stamp duty is separate | T (copy of 2021) |
| China — Electronic Signature Law | Art 3: not refused where the parties agreed to use it | Art 13 reliable: exclusive to and controlled by the signer, changes to signature and content detectable; equals handwritten or seal (Art 14) | marriage, adoption, inheritance; land; utility cut-off | T (translation; 2019 changes ?) |
| Japan — Act 102 of 2000 | allowed by agreement | Art 3 presumes the record genuine when signed by the principal | ? | O |
| South Korea — Electronic Signature Act, rewritten 2020 | accredited certificates lost their special status | recognised providers | ? | S |
| Taiwan — amended 2024-05-15 | Arts 4, 5; the other side must get a chance to object | Art 6 digital signature with an approved certificate: presumed signed in person | set by other laws | T |
| Hong Kong — Cap 553 | s6(1): reliable, appropriate and agreed by the recipient | digital signature when a government entity is party (s6(1A)) | Schedule 1 | O |
| Singapore — ETA 2010 | s8 | s18 secure electronic signature | wills, land and others in the First Schedule | S |
| Vietnam — Law 20/2023 | Art 23.1 | Art 23.2 digital or secure specialised signature equals handwritten | people may need a public digital signature | S |
| Indonesia, Malaysia, Thailand, Philippines | recognised | Indonesia: certified provider; Malaysia: Digital Signature Act 1997 | family and inheritance (Thailand) | S |
| UAE — Decree-Law 46/2021 | recognised | qualified, through approved providers | no general list | S |
| Australia — ETA 1999 | s10 | – | state rules | ? |

## Signing: what the product does
**Level.** `agreements.signature_level` is `simple`, `advanced` or `qualified`. Keystead itself makes **simple** signatures, sealed. The other two are available only through a connected signing provider, and the level shown afterwards comes from the provider's certificate, worded "declared by <provider>". Without a provider, choosing them blocks sending. The words *legally binding*, *compliant*, *qualified* and *advanced* never appear except for that provider result and in guidance quoting a law.

**Provider.** Cloud Signature Consortium API v2 (`credentials/list`, `credentials/info`, OAuth2 `scope=credential`, `signatures/signHash`): only the hash leaves the server. Tested against a fake server; a real provider needs the operator's contract.

**Who signed.** Methods: `link`, `access_code`, `email_code`, `sms_code` (operator's gateway), `account` (signed-in member enters password, plus 2FA code if on; two components as in 21 CFR 11.200). The certificate names the method used and what it does and doesn't prove.

**Not changed since.** Three independent layers: SHA-256 of what was shown; hash-chained evidence; and the finished PDF sealed with the organisation's certificate (PAdES, `ETSI.CAdES.detached`), with an RFC 3161 timestamp over it when a timestamp service is set. The timestamp is what protects against the operator's own database being rewritten. A self-made certificate proves the file is unchanged, not who the organisation is; the verify page says so. An organisation may import its own certificate. Anyone can check a file at `/verify` without an account; the file isn't kept.

**Consent and intent.** Before signing, a person sees who is asking, the disclosure (paper copy on request, how to withdraw, what device is needed, contact), and the privacy notice. We store the exact version and language shown and that they opened the document in the format used (15 USC 7001(c)(1)(C)(ii)). "Sign another way" is always offered (Taiwan Art 5(4), UETA s5). Withdrawing consent before signing stops the request and tells the sender.
**On the page** each signature carries printed name, date and time with zone, and meaning (signed, approved, witnessed…): 21 CFR 11.50.
**Keeping.** Everyone gets the signed PDF and certificate and can fetch them later; both stay readable without Keystead.

**Fit check.** `document_type` and the places involved (`governing_law`, each recipient's `country`) are checked against `crates/server/data/jurisdictions.json`: rule, reference, link, basis, date checked. It returns `info | caution | stop`, for instance "In India, wills are outside the electronic signature law." A `stop` can be overridden by a manager with a reason, which goes into the evidence. Unknown place or basis: say "not checked", never "fine".

**Languages.** The signing pages, emails and certificate exist in English, German, French, Spanish, Italian, Dutch, Polish, Portuguese, Hindi, Japanese, Korean, Simplified Chinese, Indonesian and Arabic (right to left). Consent wording outside English is marked in Settings as needing review. Names print in any script.

## Privacy
| Law | Points that shape the product | Basis |
|---|---|---|
| EU/UK GDPR | rights Arts 15–21; erasure yields to legal duties and claims (17(3)(b),(e)); privacy by default (25); processor contract (28); records (30); security (32); breach to authority in 72 h (33), to people if high risk (34); impact assessment (35); transfers (44) | T from a mirror |
| US: CCPA/CPRA and state laws | know, delete, correct, opt out of sale, limit sensitive data | O |
| India DPDP Act 2023, Rules 2025 (phased over 18 months) | separate plain notice per purpose; requests within 90 days; breach to people without delay, detailed report to the Board within 72 h (S); nominee may act | O |
| Singapore PDPA | notifiable breach to the regulator within 3 calendar days of assessing; 500 or more people is significant | O via search |
| China PIPL, Japan APPI, others | breach and transfer rules exist; details ? | ? |

- **Requests** (`privacy_requests`): kind access·export·rectify·erase·restrict·object·portability·withdraw, subject email, place, due date (30 days, or 90 for India; can be changed), status, decision, reason. Public form at `/privacy/{org}`; identity is confirmed by an emailed code before anyone sees data.
- **Find** gathers what is held about a person over every table that can hold it, from one declared map (`personal data` in the registry), so a new table without a declaration fails a test. **Export** is JSON plus readable HTML; other people's data is removed.
- **Erase** shows first what goes, what stays and why. Signed agreements, invoices and evidence stay while a retention rule or legal hold applies; contact fields elsewhere are cleared and the name becomes "Removed person". The evidence chain still verifies afterwards: personal values in evidence are stored as `{salted hash, value}` and only the value is erased.
- **Restrict** keeps the record but blocks mails, automations and edits. **Object** adds the address to the suppression list, which every non-transactional mail checks.
- **Retention** rules per type: keep for n months after an event, then erase or anonymise; a dry run comes first, and nothing runs until an admin switches it on. **Legal hold** wins over everything.
- **Processing register** starts filled in with what the product actually does; export as CSV. **Breach log** shows each place's deadline as a clock. It never sends anything to an authority.
- **Minimise**: signer IP addresses can be shortened or not kept (setting; noted on the certificate). No drawing speed or pressure is recorded, so a drawn signature isn't biometric data. No analytics or outside requests from public pages.
- **Where data lives** is the operator's choice; Settings lists every outside service switched on and what it receives.

## Access for everyone
Public pages follow WCAG 2.2 AA: keyboard only, screen reader labels, 200 % zoom, typed signature as an equal alternative to drawing, no time limit without warning. The EU Accessibility Act covers consumer services since 28 June 2025 (S).
