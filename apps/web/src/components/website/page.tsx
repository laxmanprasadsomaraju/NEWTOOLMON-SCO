/** The public website. Its texts come from Payload (Content, Website); the figures in it are those of the sample company. */
import './website.css'
import type { Website } from '@/lib/website'
import { Door } from './door'
import { Ask, Commands, Rise, Roles } from './parts'
import { Story } from './story'
const SETUP = `awk -F= '/^(POSTGRES_PASSWORD|APP_DB_PASSWORD|PAYLOAD_SECRET|PROXY_SECRET)=$/ { c = "openssl rand -hex 32"; c | getline r; close(c); print $1 "=" r; next } 1' .env.example > .env`
export function WebsitePage({ w, name, logo }: { w: Website; name: string; logo: string | null }) {
  const code = /^https:\/\//.test(w.source) ? w.source : null
  return <div className="ws">
    <a href="#how" className="ws-skip" data-action="website.page.skip">Skip to the content</a>
    <header className="ws-top"><a href="/welcome" data-action="website.page.top" className="ws-name"><img src={logo ?? '/icon.svg'} alt="" />{name}</a><nav aria-label="Page"><a href="#how" data-action="website.page.how">How it works</a><a href="#roles" data-action="website.page.roles">Who it is for</a><a href="#agents" data-action="website.page.agents">Agents</a><a href="#start" data-action="website.page.install">Install</a></nav><a href="/login" data-action="website.page.sign-in" className="ws-sign">Sign in</a></header>
    <main id="main">
      <Door headline={w.headline} lead={w.lead} picture="/website/dashboard.webp" actions={<div className="ws-actions"><a href="#start" data-action="website.page.start" className="ws-button">Install it</a>{code && <a href={code} data-action="website.page.source" className="ws-quiet">Read the source code</a>}</div>} />
      {w.steps.length > 0 && <Story w={w} />}
      {w.roles.length > 0 && <section id="roles" className="ws-wrap"><Rise><h2>{w.rolesTitle}</h2></Rise><Roles roles={w.roles} /></section>}
      <section id="agents" className="ws-black"><div className="ws-wrap ws-pair"><Rise><h2>{w.agentsTitle}</h2><p>{w.agentsText}</p></Rise><Rise><Ask /></Rise></div></section>
      {w.own.length > 0 && <section className="ws-wrap ws-own"><Rise><h2>{w.ownTitle}</h2></Rise><dl>{w.own.map((o) => <Rise key={o.title}><dt>{o.title}</dt><dd>{o.text}</dd></Rise>)}</dl></section>}
      <section id="start" className="ws-wrap ws-start"><Rise><h2>{w.startTitle}</h2><p>{w.startText}</p></Rise><Commands lines={[`git clone ${code ?? 'https://github.com/laxmanprasadsomaraju/NEWTOOLMON-SCO'}.git keystead && cd keystead`, SETUP, 'docker compose up -d --build --wait']} />{code && <p className="ws-more"><a href={`${code}/blob/main/INSTALL.md`} data-action="website.page.guide">The whole guide, with sample data and answers when something doesn’t work</a></p>}</section>
      {w.questions.length > 0 && <section className="ws-wrap ws-questions"><h2>Questions</h2><div>{w.questions.map((q) => <details key={q.question} data-item={q.question} name="questions"><summary data-action="website.page.question">{q.question}</summary><p>{q.answer}</p></details>)}</div></section>}
    </main>
    <footer className="ws-foot"><div className="ws-wrap"><span>{name}, free software under Apache 2.0</span>{code && <a href={code} data-action="website.page.footer-source">Source code</a>}<a href="/login" data-action="website.page.footer-sign-in">Sign in</a></div></footer>
  </div>
}
