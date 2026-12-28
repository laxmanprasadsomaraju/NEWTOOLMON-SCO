# The website

A public page at `/welcome` that explains Keystead to somebody who has never seen it. It works without signing in, on phones, with the keyboard, and without motion for people who asked their device for less of it.

| Part | What it shows |
|---|---|
| The door | An arch builds itself from the parts of a business. Scrolling leads through its door into the product. |
| One job | Deal, quote, project, hours and invoice, with the same figure from start to end. |
| Roles | What an owner, project manager, consultant, finance person, client and new colleague see. |
| Agents | A small example you can try: the agent waits for your yes. |
| Ownership, installing, questions | Plain facts, three commands to copy, and honest answers. |

## Change it

Open **/admin** as the owner, then **Website**. Every heading, text, step, role and question can be changed, added or removed there, and each role can have a picture of its own. Changes show at once. The texts of the small moving pictures are part of the page (`apps/web/src/components/website`).

Two switches:

- **Show the website**: off means `/welcome` answers "not found".
- **Visitors who aren't signed in land here first**: off by default, so that `/` leads to signing in. Turn it on when the address is meant for the public.

On an installation where anybody may register (`OPEN_SIGNUP=true`), the website can't be edited, because one owner shouldn't speak for all organisations.

## Put it on the internet

The website is part of the web app, so it is wherever Keystead runs. [Install it](../INSTALL.md) on a server and point your domain at it.
