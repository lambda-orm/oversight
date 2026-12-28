// The tree of a connection: what its oversight defines and what there is, in the order of the scenario (docs/OVERSIGHT.md
// §4.9): the domain (the services, in one list with its search, and the volumes), the application (nothing yet) and the
// infrastructure: in, who looks (the views, each with its roles), and out, what oversight reaches (the sources where they run, where the logs,
// metrics and traces are, the networks and the hosts, or nodes of kubernetes). No DOM: node --test.
import type { Definition, Hosts, Status, Text, Things, Topology, View } from '@lambdaorm/oversight-ui'
import type { Section } from './define-fields.ts'
import { type Lang, type TextKey, t } from './texts.ts'

export type Kind = 'services' | 'service' | 'view' | 'source' | 'signal' | 'hosts' | 'host' | 'open' | 'network' | 'volume' | 'define' | 'preferences'

/** What a tab shows: a thing of a connection */
export interface Target { conn: string, kind: Kind, id?: string }
export const keyOf = (target: Target) => [target.conn, target.kind, target.id ?? ''].join('|')

/** What is known of a connection */
export interface Data {
	status?: Status
	/** Of its default view: the layers, with their titles */
	topology?: Topology
	views?: View[]
	definition?: Definition
	hosts?: Hosts
	/** What its YAML has, for who may change it */
	things?: Things
	error?: string
}

export type RowIcon = 'services' | 'domain' | 'application' | 'infrastructure' | 'in' | 'out' | 'role' | 'service' | 'view' | 'source' | 'signal' | 'host' | 'open' | 'network' | 'volume' | 'stage'

export interface Row {
	key: string
	label: string
	icon: RowIcon
	/** The dot of its state */
	state?: string
	/** At its right: how many, the active one */
	note?: string
	title?: string
	/** What isn't used now */
	faint?: boolean
	/** What it opens; without it, it only unfolds */
	target?: Target
	/** Where it is written, to change it */
	edit?: Target
	/** Adds another one */
	add?: Target
	children?: Row[]
	/** Its children are filtered by what is typed under it */
	search?: boolean
	/** Unfolded until the person folds it */
	open?: boolean
}

/** The tab of a thing of the definition; without a name, of a new one */
export const define = (conn: string, section: Section, name = ''): Target => ({ conn, kind: 'define', id: `${section}/${name}` })
export const defined = (target: Target): { section: Section, name: string } => {
	const [section, ...name] = target.id!.split('/')
	return { section: section as Section, name: name.join('/') }
}

export const words = (text: Text | null | undefined, lang: string): string => {
	if (text == null) return ''
	return typeof text === 'string' ? text : text[lang] ?? text.en ?? Object.values(text)[0] ?? ''
}

const HOST_STATE: Record<string, string> = { ready: 'running', notReady: 'blocked' }

const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** Whether a service has every word: in its name, what it is, its tags, group, criticality or protocols */
export const found = (s: Status['services'][number], search: string, lang: string): boolean => {
	const all = plain([s.name, words(s.description, lang), s.group, s.criticality, ...s.tags ?? [], ...s.protocols ?? []].filter(Boolean).join(' '))
	return plain(search).split(/\s+/).every(word => all.includes(word))
}

export const treeOf = (conn: string, data: Data, lang: Lang, search = ''): Row[] => {
	const key = (...parts: string[]) => [conn, ...parts].join('|')
	const services = data.status?.services ?? []
	const { things } = data
	const names = (section: Section) => things?.sections[section]?.map(x => x.name) ?? []
	const add = (section: Section) => things && { add: define(conn, section) }
	const edit = (section: Section, name: string) => names(section).includes(name) ? { edit: define(conn, section, name) } : {}
	/** The ones that are only in the YAML: nothing else is told of them */
	const written = (section: Section, label: TextKey = section as TextKey): Row[] => !things ? [] : [{ key: key('written', section), label: t(lang, label), icon: 'stage', note: String(names(section).length), ...add(section),
		children: names(section).map(name => ({ key: key('written', section, name), label: name, icon: 'stage', target: define(conn, section, name) })) }]
	const whole = (section: Section): Row[] => !things ? [] : [{ key: key('written', section), label: t(lang, section as TextKey), icon: 'stage', faint: !names(section).length, target: define(conn, section, section) }]
	// one that no source of the stage has isn't missing: it isn't counted
	const here = services.filter(s => s.inStage !== false)
	const running = here.filter(s => s.workload.state === 'running').length
	const service = (s: Status['services'][number]): Row => ({
		key: key('service', s.id), label: s.name, icon: 'service', ...s.inStage === false ? { faint: true } : { state: s.workload.state }, target: { conn, kind: 'service', id: s.id }, ...edit('services', s.id.split('/').at(-1)!),
		title: [s.id, words(s.description, lang), s.criticality && `${t(lang, 'criticality')}: ${s.criticality}`, s.inStage === false && t(lang, 'notInStage')].filter(Boolean).join('\n')
	})
	const d = data.definition
	const users = (section: 'networks' | 'volumes', kind: 'network' | 'volume'): Row[] => !d?.[section]?.length && !things ? [] : [{
		key: key(section), label: t(lang, section), icon: kind, ...add(section), children: (d?.[section] ?? []).map(x => ({
			key: key(kind, x.name), label: x.name, icon: kind, faint: !x.services.length, note: String(x.services.length), title: words(x.title, lang), target: { conn, kind, id: x.name }, ...edit(section, x.name) })) }]
	const domain: Row[] = [{ key: key('services'), label: t(lang, 'services'), icon: 'services', note: services.length ? `${running}/${here.length}` : undefined, open: true, search: true, ...add('services'),
		target: { conn, kind: 'services' }, children: services.filter(s => found(s, search, lang)).sort((a, b) => a.name.localeCompare(b.name)).map(service) }, ...users('volumes', 'volume'),
		...written('nodes', 'otherNodes'), ...written('layers'), ...written('sites'), ...whole('order'), ...whole('defaults')]
	const out: Row[] = []
	if (d?.sources?.length || things) {
		out.push({ key: key('sources'), label: t(lang, 'sources'), icon: 'source', open: true, ...add('sources'), children: (d?.sources ?? []).map(s => ({
			key: key('source', s.name), label: s.name, icon: 'source' as const, note: s.adapter ?? '—', faint: !s.adapter, title: words(s.title, lang), target: { conn, kind: 'source' as const, id: s.name }, ...edit('sources', s.name) })) })
	}
	out.push(...written('stages'))
	if (d?.observability?.length || things) {
		// a set is of some stages: a signal is told of the one that is seen, and with several sets they are listed as they are written
		const all = names('observability')
		const sets = new Set(all.map(n => n.includes('/') ? n.split('/')[0] : ''))
		const signal = (s: string) => sets.size === 1 ? all.find(n => n.split('/').at(-1) === s) : undefined
		out.push({ key: key('observability'), label: t(lang, 'observability'), icon: 'signal', open: true, ...add('observability'), children: [...(d?.observability ?? []).map((s): Row => ({
			key: key('signal', s.signal, s.name), label: t(lang, s.signal), icon: 'signal' as const, note: s.name, title: `${s.name} · ${s.adapter}`, target: { conn, kind: 'signal' as const, id: `${s.signal}/${s.name}` }, ...signal(s.signal) ? { edit: define(conn, 'observability', signal(s.signal)) } : {} })),
			...sets.size > 1 ? all.map((name): Row => ({ key: key('written', 'observability', name), label: name, icon: 'signal', faint: true, target: define(conn, 'observability', name) })) : []] })
	}
	out.push(...users('networks', 'network'), ...written('volumeMappings'), ...written('mappings'), ...whole('placement'))
	// what a machine is called depends on its platform
	const kubernetes = new Set(d?.sources?.filter(s => s.adapter === 'kubernetes').map(s => s.name))
	const machines = data.hosts?.hosts ?? []
	const several = new Set(machines.map(h => h.platform)).size > 1
	for (const [name, list] of [['hosts', machines.filter(h => !kubernetes.has(h.platform))], ['nodes', machines.filter(h => kubernetes.has(h.platform))]] as [TextKey, typeof machines][]) {
		if (!list.length) continue
		out.push({ key: key(name), label: t(lang, name), icon: 'host', note: String(list.length), target: { conn, kind: 'hosts', id: name }, children: list.map(({ platform, host }) => ({
			key: key('host', platform, host.name), label: host.name, icon: 'host', state: HOST_STATE[host.state] ?? 'unknown', note: several ? platform : undefined, title: [host.name, platform, host.os].filter(Boolean).join(' · '),
			target: { conn, kind: 'host', id: `${platform}/${host.name}` } })) })
	}
	const into: Row[] = []
	if (data.views?.length || things) {
		into.push({ key: key('views'), label: t(lang, 'views'), icon: 'view', open: true, ...add('views'), children: (data.views ?? []).map(v => ({
			key: key('view', v.name), label: words(v.title, lang) || v.name, icon: 'view', title: [v.name, words(v.description, lang)].filter(Boolean).join('\n'),
			note: v.default ? t(lang, 'byDefault') : undefined, target: { conn, kind: 'view', id: v.name }, ...edit('views', v.name),
			// a view as each role sees it
			...v.roles?.length ? { children: v.roles.map((r): Row => ({ key: key('view', v.name, r.name), label: words(r.title, lang) || r.name, icon: 'role', title: [`${v.name} · ${r.name}`, words(r.description, lang)].filter(Boolean).join('\n'),
				target: { conn, kind: 'view', id: `${v.name}/${r.name}` } })) } : {} })) })
	}
	const rows: Row[] = [{ key: key('domain'), label: t(lang, 'domain'), icon: 'domain', open: true, children: domain }]
	const sides = ([['in', into], ['out', out]] as const).filter(([, inside]) => inside.length)
	if (sides.length) {
		rows.push({ key: key('application'), label: t(lang, 'application'), icon: 'application', faint: true, title: t(lang, 'applicationHint') },
			{ key: key('infrastructure'), label: t(lang, 'infrastructure'), icon: 'infrastructure', open: true, children: sides.map(([side, children]) => ({ key: key(side), label: t(lang, side), icon: side, title: t(lang, `${side}Hint`), open: true, children })) })
	}
	rows.push(...whole('vars'))
	return rows
}

/** The rows seen, in their order, each with its depth: the ones of what is folded aren't */
export const visible = (rows: Row[], folded: Record<string, boolean>, level = 0): { row: Row, level: number, open?: boolean }[] => rows.flatMap(row => {
	const open = row.children?.length || row.search ? !(folded[row.key] ?? !row.open) : undefined
	return [{ row, level, open }, ...open ? visible(row.children ?? [], folded, level + 1) : []]
})

/** The row that opens a target */
export const rowOf = (rows: Row[], target: Target): Row | undefined => {
	for (const row of rows) {
		if (row.target && keyOf(row.target) === keyOf(target)) return row
		const inside = row.children && rowOf(row.children, target)
		if (inside) return inside
	}
	return undefined
}
