import type { Field, GlobalConfig } from 'payload'
import { DEFAULT_WEBSITE as D, SCENES, SCREENS } from '../lib/website'
const line = (name: string, label: string, v?: string): Field => ({ name, label, type: 'text', required: true, defaultValue: v }), long = (name: string, label: string, v?: string): Field => ({ name, label, type: 'textarea', required: true, defaultValue: v })
const words = (l: readonly string[]) => l.map((value) => ({ value, label: value.replace('-', ' ') }))
/** The public website at /welcome. Texts and pictures are changed here; the moving parts belong to the page. */
export const Website: GlobalConfig = {
  slug: 'website', label: 'Website',
  admin: { description: 'The public page at /welcome. Changes show at once.' },
  access: { read: () => true, update: ({ req }) => process.env.OPEN_SIGNUP !== 'true' && (req.user as { role?: string } | null)?.role === 'owner' },
  fields: [
    { type: 'row', fields: [{ name: 'shown', label: 'Show the website', type: 'checkbox', defaultValue: D.shown }, { name: 'front', label: 'Visitors who aren’t signed in land here first', type: 'checkbox', defaultValue: D.front }] },
    { type: 'tabs', tabs: [
      { label: 'Top', fields: [line('headline', 'Headline', D.headline), long('lead', 'Text below it', D.lead), { name: 'source', label: 'Address of the source code', type: 'text', defaultValue: D.source, validate: (v: unknown) => !v || /^https:\/\/\S+$/.test(String(v)) || 'Use an address that starts with https://' }] },
      { label: 'One job', fields: [line('storyTitle', 'Heading', D.storyTitle), long('storyText', 'Text', D.storyText), { name: 'steps', type: 'array', maxRows: 8, defaultValue: D.steps, fields: [{ name: 'scene', label: 'Moving picture', type: 'select', required: true, options: words(SCENES) }, line('title', 'Title'), long('text', 'Text')] }] },
      { label: 'Roles', fields: [line('rolesTitle', 'Heading', D.rolesTitle), { name: 'roles', type: 'array', maxRows: 10, defaultValue: D.roles, fields: [line('name', 'Role'), line('title', 'Title'), long('text', 'Text'), { name: 'screen', label: 'Screen', type: 'select', required: true, defaultValue: 'dashboard', options: words(SCREENS) }, { name: 'picture', label: 'Own picture instead', type: 'upload', relationTo: 'media' }] }] },
      { label: 'Agents and ownership', fields: [line('agentsTitle', 'Heading about agents', D.agentsTitle), long('agentsText', 'Text about agents', D.agentsText), line('ownTitle', 'Heading about ownership', D.ownTitle), { name: 'own', label: 'Points', type: 'array', maxRows: 8, defaultValue: D.own, fields: [line('title', 'Title'), long('text', 'Text')] }] },
      { label: 'Start and questions', fields: [line('startTitle', 'Heading', D.startTitle), long('startText', 'Text', D.startText), { name: 'questions', type: 'array', maxRows: 20, defaultValue: D.questions, fields: [line('question', 'Question'), long('answer', 'Answer')] }] },
    ] },
  ],
}
