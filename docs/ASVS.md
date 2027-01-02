# The OWASP list for applications

[ASVS 5.0](https://github.com/OWASP/ASVS) is a public list of what a secure application should do. Here is how Keystead stands against levels 1 and 2, which are meant for applications that hold business data: 253 points. Level 3, for the highest risk, wasn't gone through.

We did this ourselves, from the code and from the tests in [SECURITY-CHECKS.md](SECURITY-CHECKS.md). It is no certificate and doesn't replace a test by somebody from outside. Points that aren't listed below are met as far as we can tell, or are about things Keystead doesn't have.

## Met in part, or your part

| Point | What is so | What to do |
|---|---|---|
| 3.4.1 Browsers stay on HTTPS | Said for a year for Keystead's own address, not for everything under it: we can't know what else runs there | Say it in your proxy if all of it uses HTTPS |
| 3.5.4 Separate applications, separate addresses | The website's editor shares the address of the application | |
| 5.2.2 A file is what its name says | The name decides how a file is treated, and its content isn't compared with it for every kind. Only pictures, PDFs, films, sound and plain text open in the browser, where nothing in them may run; all others are downloads | |
| 5.4.3 Files are checked for viruses | Built in, with ClamAV beside Keystead. Off until you switch it on, as it needs 2 GB of memory | [Switch it on](SELF-HOSTING.md#checking-uploads-for-viruses) |
| 6.3.3 A second step for everybody | Offered, and can be required for a whole organisation. Not on by itself | Settings → Security |
| 7.3.1 Signing out after a while without use | Can be set. Without it a sign-in ends after 30 days | Settings → Security |
| 12.1, 12.2 HTTPS with good settings | Done by the proxy in front | [SELF-HOSTING.md](SELF-HOSTING.md) |
| 12.3 Encryption between the parts | Website, engine and database talk unencrypted on the private network of one machine | On several machines, use a connection to the database with TLS |
| 13.2.4 A list of addresses the server may call | Private networks are closed and redirects aren't followed. Any public address is allowed, as webhooks need that | Limit it in your firewall |
| 13.3.1 A vault for secrets | Stored keys are encrypted. The key to them is a file or a setting on the server | Hand it in from your vault as `SECRET_KEY` |
| 15.1.2 A list of all parts | The two lock files name every package with its version and checksum. There is no file in an SBOM format | GitHub makes one from them: Insights → Dependency graph |
| 16.4.3 The log is kept elsewhere too | Can be sent to an address of yours as it happens. Not on by itself | Settings → Security |

## Not about Keystead

Calls by sound or picture (17), GraphQL (4.3, switched off), LDAP, XPath, LaTeX, JNDI and memcache (1.2, 1.3). Being a sign-in server for others (10.4, 10.6, 10.7) is the job of the optional one; its own makers answer for that.

## What going through it changed

- A new password can't be mostly the person's own name, address or company
- The second step can only be set up right after signing in or with the password, and doing so ends the other sign-ins made with a password
- When somebody who is signed in reaches for something they have no right to, the security log says so
- Over HTTPS, cookies carry names that only this address can set
- Browsers keep to HTTPS for a year instead of half of one
- Uploads can be checked for viruses
