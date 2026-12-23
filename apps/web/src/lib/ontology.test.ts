import { expect, it } from 'vitest'
import { slugOf, visibleTypes, type ObjType, type Ontology } from './ontology'
const t = (key: string, module: string): ObjType => ({ key, name: key, plural: `${key}s`, icon: null, color: null, description: null, synonyms: key === 'company' ? ['Client'] : [], certified: true, source: key, module, properties: [], count: 0 }), l = (from: string, to: string) => ({ key: `${from}.${to}`, name: 'x', inverse_name: 'y', from, to, cardinality: 'many_one', builtin: true, via: null })
const o: Ontology = { objects: [t('company', 'crm'), t('deal', 'crm'), t('project', 'projects')], links: [l('deal', 'company'), l('project', 'company')] }
it('shows chosen areas and keeps the neighbours of the selection', () => { expect(visibleTypes(o, new Set(['crm']), '', null).links).toHaveLength(1); expect(visibleTypes(o, new Set(['crm']), '', 'company').objects).toHaveLength(3); expect(visibleTypes(o, new Set(['crm']), 'client', null).objects.map((x) => x.key)).toEqual(['company']) })
it('makes safe keys', () => { expect(slugOf('Büro Räume 2!')).toBe('bu_ro_ra_ume_2'); expect(slugOf('3D parts')).toBe('d_parts') })
