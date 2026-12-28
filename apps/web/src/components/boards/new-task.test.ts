import { expect, test } from 'vitest'
import { placeFor, placeName, type Place } from './new-task'

const id = (n: number) => `00000000-0000-4000-8000-00000000000${n}`, at = (n: number, name: string, project: string | null, last: string | null = null): Place => ({ board_id: id(n), name, project: project ? { id: id(n + 4), name: project, client: null } : null, people: true, date: true, last_used: last })
test('a task goes to the page one is on, else where the last one went, and never to a guess', () => {
  const l = [at(1, 'Tasks', 'Site', '2030-01-01'), at(2, 'Plan', null)]
  expect(placeFor(l, `/boards/${id(2)}`)?.board_id).toBe(id(2)); expect(placeFor(l, `/projects/${id(5)}`)?.board_id).toBe(id(1)); expect(placeFor(l, '/home')?.board_id).toBe(id(1)); expect(placeFor([l[1]!], '/home')?.board_id).toBe(id(2)); expect(placeFor([at(3, 'A', null), at(4, 'B', null)], '/home')).toBeUndefined(); expect(placeFor([], '/home')).toBeUndefined()
})
test('two places of the same name say which board they are', () => { const l = [at(1, 'Tasks', 'Site'), at(2, 'Site', null), at(3, 'Plan', 'Other')]; expect(l.map((p) => placeName(p, l))).toEqual(['Site · Tasks', 'Site', 'Other']) })
