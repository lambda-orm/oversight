// What the form of each section of the definition shows, and how it is taken from what is written and put back in it, without DOM.
// What the form doesn't show is kept, and is edited as YAML.
import type { TextKey } from './texts.ts'

export type Section = 'services' | 'volumes' | 'nodes' | 'layers' | 'sites' | 'order' | 'defaults' | 'sources' | 'stages' | 'observability' | 'networks' | 'mappings' | 'volumeMappings' | 'placement' | 'vars' | 'views'
export type Map = Record<string, unknown>
/** What a field may be filled with */
export type From = 'services' | 'volumes' | 'groups' | 'sources' | 'layers' | 'mappings' | 'nodes'

export interface Field {
	/** Where it is: `license.name` */
	path: string
	label: TextKey
	/** `local`: a text that may be one by language; `words`: a list; `sees`: what a role sees, where an empty list isn't the same as none; `chosen`: which services; `rows`: a list of maps; `pairs`: a map of texts */
	kind?: 'text' | 'number' | 'flag' | 'local' | 'words' | 'sees' | 'choice' | 'chosen' | 'rows' | 'pairs'
	options?: string[]
	from?: From
	required?: boolean
	hint?: TextKey
	columns?: Field[]
	/** The rows are a map, by this column */
	key?: string
}

const TITLE: Field = { path: 'title', label: 'title', kind: 'local' }
const DESCRIPTION: Field = { path: 'description', label: 'description', kind: 'local' }
const CHOSEN: Field = { path: 'services', label: 'services', kind: 'chosen', hint: 'chosenHint' }
const RELATIONS: Field = { path: 'relations', label: 'relations', kind: 'rows', columns: [{ path: 'to', label: 'relationTo', from: 'nodes', required: true }, { path: 'kind', label: 'kind', kind: 'choice', options: ['calls', 'reads', 'writes', 'publishes'] }, { path: 'label', label: 'whatTravels' }, { path: 'required', label: 'isRequired', kind: 'flag' }] }
const named = (label: TextKey): Field => ({ path: 'name', label, required: true })

export const FIELDS: Partial<Record<Section, Field[]>> = {
	services: [DESCRIPTION, { path: 'group', label: 'group', from: 'groups' }, { path: 'layer', label: 'layer', from: 'layers' }, { path: 'criticality', label: 'criticality' },
		{ path: 'tags', label: 'tags', kind: 'words' }, { path: 'protocols', label: 'protocols', kind: 'words' },
		{ path: 'siteUrl', label: 'siteUrl' }, { path: 'repositoryUrl', label: 'repositoryUrl' }, { path: 'wikiUrl', label: 'wikiUrl' }, { path: 'license.name', label: 'license' }, { path: 'license.url', label: 'licenseUrl' },
		RELATIONS,
		{ path: 'ports', label: 'ports', kind: 'rows', key: 'port', columns: [{ path: 'port', label: 'port', required: true }, { path: 'name', label: 'name' }, { path: 'protocol', label: 'protocol' }] },
		{ path: 'endpoints', label: 'endpoints', kind: 'rows', columns: [named('name'), { path: 'url', label: 'address', required: true }, { path: 'protocol', label: 'protocol', kind: 'choice', options: ['http', 'sse', 'websocket', 'mcp'] }, { path: 'docs', label: 'openApi' }] },
		{ path: 'volumes', label: 'volumes', kind: 'rows', columns: [{ ...named('name'), from: 'volumes' }, { path: 'path', label: 'path' }, { path: 'readOnly', label: 'readOnly', kind: 'flag' }] },
		{ path: 'health.path', label: 'healthPath' }, { path: 'health.port', label: 'healthPort', kind: 'number' },
		{ path: 'workload', label: 'workload', hint: 'workloadHint' }, { path: 'protected', label: 'protected', kind: 'flag', hint: 'protectedHint' }, { path: 'optional', label: 'optional', kind: 'flag', hint: 'optionalHint' }],
	volumes: [TITLE, DESCRIPTION],
	nodes: [{ path: 'kind', label: 'kind', kind: 'choice', options: ['external', 'hardware', 'device', 'host'], required: true }, TITLE, DESCRIPTION, { path: 'layer', label: 'layer', from: 'layers' }, RELATIONS],
	layers: [TITLE, DESCRIPTION, { path: 'order', label: 'position', kind: 'number' }, { path: 'groups', label: 'groups', kind: 'words' }],
	sites: [TITLE, DESCRIPTION],
	order: [{ path: 'start', label: 'orderStart', kind: 'words', hint: 'orderHint' }, { path: 'stop', label: 'orderStop', kind: 'words' }],
	stages: [TITLE, DESCRIPTION, { path: 'sources', label: 'sources', kind: 'words', hint: 'stageSourcesHint' }, { path: 'observability', label: 'observability', hint: 'stageSetHint' }, { path: 'vars', label: 'vars', kind: 'pairs' }],
	observability: [{ path: 'adapter', label: 'adapter', required: true }, { path: 'url', label: 'address' }, { path: 'mapping', label: 'mappings', from: 'mappings' }],
	networks: [TITLE, DESCRIPTION, { path: 'network', label: 'onPlatform' }, CHOSEN],
	volumeMappings: [{ path: 'source', label: 'onPlatform', required: true }, { path: 'type', label: 'kind', kind: 'choice', options: ['volume', 'bind', 'pvc'] }],
	vars: [{ path: '', label: 'vars', kind: 'pairs' }],
	views: [TITLE, DESCRIPTION, CHOSEN, { path: 'layers', label: 'layers', kind: 'rows', columns: [named('name'), { path: 'title', label: 'title', kind: 'local' }, CHOSEN] },
		{ path: 'roles', label: 'roles', kind: 'rows', hint: 'rolesHint', columns: [named('name'), { path: 'title', label: 'title', kind: 'local' }, { path: 'see', label: 'sees', kind: 'sees' }, CHOSEN] }]
}

/** The ones there is only one of, named as their section */
export const WHOLE = new Set<Section>(['order', 'defaults', 'placement', 'vars'])
/** What a new thing starts with */
export const BEGUN: Partial<Record<Section, Map>> = { nodes: { kind: 'external' }, sources: { adapter: 'docker' } }

export const isMap = (v: unknown): v is Map => typeof v === 'object' && v !== null && !Array.isArray(v)

export const at = (value: unknown, path: string): unknown => path === '' ? value : path.split('.').reduce<unknown>((v, key) => isMap(v) ? v[key] : undefined, value)

const nothing = (v: unknown) => v === undefined || v === '' || v === false || (Array.isArray(v) && !v.length) || (isMap(v) && !Object.keys(v).length)

/** The same with something else in a place; with nothing, without it */
export const put = (value: Map, path: string, to: unknown): Map => {
	if (path === '') return isMap(to) ? to : {}
	const [key, ...rest] = path.split('.')
	const inner = value[key]
	const next = rest.length ? put(isMap(inner) ? inner : {}, rest.join('.'), to) : to
	if (nothing(next)) { const { [key]: _, ...left } = value; return left }
	return { ...value, [key]: next }
}

export const text = (v: unknown): string => v == null ? '' : isMap(v) || Array.isArray(v) ? JSON.stringify(v) : String(v)

/** A text by language is seen, and changed, in the one of the person */
export const local = (v: unknown, lang: string): string => isMap(v) ? text(v[lang] ?? '') : text(v)
export const withLocal = (v: unknown, lang: string, to: string): unknown => {
	if (!isMap(v)) return to
	const { [lang]: _, ...others } = v
	return to ? { ...v, [lang]: to } : others
}

export const words = (typed: string): string[] => typed.split(',').map(x => x.trim()).filter(Boolean)

/** What a role sees: nothing written is everything, and `none`, only the state */
export const sees = (v: unknown, by = ', '): string => !Array.isArray(v) ? '' : v.length ? v.map(text).join(by) : 'none'
export const seen = (typed: string): string[] | undefined => {
	const all = typed.split(/[,+]/).map(x => x.trim()).filter(Boolean)
	return all.length ? all.filter(x => x !== 'none') : undefined
}
/** A row with something else in a column */
export const placed = (row: Map, column: Field, to: unknown): Map => column.kind === 'sees' && Array.isArray(to) ? { ...row, [column.path]: to } : put(row, column.path, to)

/** Which services, in a line: `web, group=back, !tag=old&site=home`; in a role, what it sees of them: `name=db&see=metrics+logs` */
export const chosen = (list: unknown): string => !Array.isArray(list) ? '' : list.map(x => {
	if (!isMap(x)) return text(x)
	const { exclude, ...by } = x
	return (exclude ? '!' : '') + Object.entries(by).map(([k, v]) => `${k}=${k === 'see' ? sees(v, '+') : text(v)}`).join('&')
}).join(', ')
export const choose = (typed: string): unknown[] => words(typed).map(x => {
	const out = x.startsWith('!')
	const rest = out ? x.slice(1) : x
	if (!out && !rest.includes('=')) return rest
	const by = Object.fromEntries((rest.includes('=') ? rest : `name=${rest}`).split('&').map(kv => { const i = kv.indexOf('='); const [k, v] = [kv.slice(0, i).trim(), kv.slice(i + 1).trim()]; return [k, k === 'see' ? seen(v) ?? [] : v] }))
	return out ? { ...by, exclude: true } : by
})

/** The rows of a list, or of a map by its key: a name alone is a row with only it */
export const rows = (value: unknown, field: Field): Map[] => {
	if (field.kind === 'pairs') return isMap(value) ? Object.entries(value).map(([key, v]) => ({ key, value: text(v) })) : []
	if (field.key) return isMap(value) ? Object.entries(value).map(([key, v]) => ({ [field.key!]: key, ...isMap(v) ? v : {} })) : []
	return Array.isArray(value) ? value.map(x => isMap(x) ? x : { [field.columns![0].path]: x }) : []
}
/** The rows as they are written: the ones without what they need aren't, yet */
export const fromRows = (list: Map[], field: Field): unknown => {
	if (field.kind === 'pairs') return Object.fromEntries(list.filter(r => r.key).map(r => [r.key, r.value ?? '']))
	const needs = field.columns!.filter(c => c.required).map(c => c.path)
	const whole = list.filter(r => needs.every(n => !nothing(r[n])))
	if (field.key) return Object.fromEntries(whole.map(r => { const { [field.key!]: key, ...rest } = r; return [text(key), rest] }))
	return whole
}

/** What is edited of what is written: a volume may be only its name on the platform */
export const opened = (section: Section, value: unknown): Map => isMap(value) ? value : section === 'volumeMappings' && typeof value === 'string' ? { source: value } : {}
export const closed = (section: Section, value: Map): unknown => section === 'volumeMappings' && Object.keys(value).length === 1 && typeof value.source === 'string' ? value.source : value

/** The endpoints of a service that is called something else now */
export const renamed = (value: Map, from: string, to: string): Map => !Array.isArray(value.endpoints) || !to ? value : { ...value, endpoints: value.endpoints.map(e => isMap(e) && typeof e.url === 'string' ? { ...e, url: e.url.replace(`://${from}:`, `://${to}:`) } : e) }

const SIGNALS = ['logs', 'metrics', 'traces', 'errors', 'alerts', 'ui']
/** Whether something may be called so in a section */
export const goodName = (section: Section, name: string): boolean => section === 'services' || section === 'nodes' ? /^[a-z0-9_-]+$/.test(name)
	: section === 'observability' ? /^([\w-][\w.-]*\/)?\w+$/.test(name) && SIGNALS.includes(name.split('/').at(-1)!) : /^[\w-][\w.-]{0,63}$/.test(name)
