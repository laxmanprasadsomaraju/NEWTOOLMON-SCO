import { expect, it } from 'vitest'
import { sceneText, signature, toStored } from './scene'
const el = (o: object) => ({ type: 'text', version: 1, ...o })
it('stores live elements and only the images they use', () => { const s = toStored({ elements: [el({ fileId: 'a' }), el({ fileId: 'b', isDeleted: true })], files: { a: 1, b: 2 }, appState: { viewBackgroundColor: '#fff' } }); expect(s.elements).toHaveLength(1); expect(s.files).toEqual({ a: 1 }) })
it('notices edits and gives search its text', () => { expect(signature({ elements: [el({})] })).not.toBe(signature({ elements: [el({ version: 2 })] })); expect(sceneText({ elements: [el({ text: 'Hi' }), el({ text: 'gone', isDeleted: true })] })).toBe('Hi') })
