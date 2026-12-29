import { expect, it } from 'vitest'
import { equal, mergeScene, sceneText, signature, toStored } from './scene'
const el = (o: object) => ({ id: 'x', type: 'text', version: 1, ...o })
it('stores live elements and only the images they use', () => { const s = toStored({ elements: [el({ fileId: 'a' }), el({ fileId: 'b', isDeleted: true })], files: { a: 1, b: 2 }, appState: { viewBackgroundColor: '#fff' } }); expect(s.elements).toHaveLength(1); expect(s.files).toEqual({ a: 1 }) })
it('notices edits and gives search its text', () => { expect(signature({ elements: [el({})] })).not.toBe(signature({ elements: [el({ version: 2 })] })); expect(sceneText({ elements: [el({ text: 'Hi' }), el({ text: 'gone', isDeleted: true })] })).toBe('Hi') })
const box = (id: string, version = 1, more = {}) => ({ id, type: 'rectangle', version, versionNonce: 1, index: `a${id}`, ...more }), sc = (...elements: ReturnType<typeof box>[]) => ({ elements }), ids = (s: { elements: readonly { id: string; version: number }[] }) => s.elements.map((e) => e.id + e.version).join(' ')
it('joins what two people drew, shape by shape', () => {
  const base = sc(box('1'), box('2'), box('3'))
  expect(ids(mergeScene(base, sc(box('1', 2), box('2'), box('3'), box('5')), sc(box('1'), box('2', 4), box('3'), box('4'))))).toBe('12 24 31 41 51')
  // Removals travel too, but never take a change with them.
  expect(ids(mergeScene(base, sc(box('1'), box('2', 2)), sc(box('3', 2))))).toBe('22 32')
  expect(ids(mergeScene(base, { elements: [box('1', 2, { isDeleted: true }), box('2'), box('3')] }, base))).toBe('21 31')
})
it('ends the same for both when they changed one shape', () => {
  const base = sc(box('1')), a = sc(box('1', 3, { versionNonce: 9 })), b = sc(box('1', 3, { versionNonce: 4 })); const x = mergeScene(base, a, b), y = mergeScene(base, b, a); expect(x.elements).toEqual(y.elements); expect(equal(x, b)).toBe(true)
  expect(mergeScene(base, a, sc(box('1', 9)), new Set(['1'])).elements[0]!.version).toBe(3)
})
it('keeps a background changed here, and takes one changed there', () => {
  const s = (c: string) => ({ elements: [], appState: { viewBackgroundColor: c } }); expect(mergeScene(s('a'), s('b'), s('a')).appState?.viewBackgroundColor).toBe('b'); expect(mergeScene(s('a'), s('a'), s('c')).appState?.viewBackgroundColor).toBe('c')
})
