// The tree of a connection: what its oversight defines and what there is, in the order of the scenario (docs/OVERSIGHT.md
// §4.9): the domain (the services, in one list with its search, and the volumes), the infrastructure (the deploy tool, where
// the logs, metrics and traces are, the networks and the hosts, or nodes of kubernetes) and the views. No DOM: node --test.
import { entriesOf, type Protocol } from './transport.ts'
import type { Definition, Hosts, Status, Text, Topology, View } from '@lambdaorm/oversight-ui'
import { type Lang, type TextKey, t } from './texts.ts'

export type Kind = 'services' | 'service' | 'view' | 'deployTool' | 'signal' | 'hosts' | 'host' | 'open' | 'network' | 'volume'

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
	error?: string
}

export type RowIcon = 'services' | 'domain' | 'infrastructure' | 'service' | 'view' | 'deployTool' | 'signal' | 'host' | 'open' | 'network' | 'volume'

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
	children?: Row[]
	/** Its children are filtered by what is typed under it */
	search?: boolean
	/** Unfolded until the person folds it */
	open?: boolean
}

export const words = (text: Text | null | undefined, lang: string): string => {
	if (text == null) return ''
	return typeof text === 'string' ? text : text[lang] ?? text.en ?? Object.values(text)[0] ?? ''
}

export const PROTOCOL: Record<Protocol, string> = { http: 'HTTP', sse: 'SSE', websocket: 'WebSocket', mcp: 'MCP' }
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
	const running = services.filter(s => s.workload.state === 'running').length
	const service = (s: Status['services'][number]): Row => ({
		key: key('service', s.id), label: s.name, icon: 'service', state: s.workload.state, note: s.criticality ?? undefined, target: { conn, kind: 'service', id: s.id },
		title: [s.id, words(s.description, lang), s.criticality && `${t(lang, 'criticality')}: ${s.criticality}`].filter(Boolean).join('\n'),
		children: entriesOf(s).map(e => ({ key: key('open', s.id, e.name), label: e.name, icon: 'open' as const, note: PROTOCOL[e.protocol], title: `${PROTOCOL[e.protocol]} · ${e.url}`,
			target: { conn, kind: 'open' as const, id: `${s.id}#${e.name}` } }))
	})
	const d = data.definition
	const users = (section: 'networks' | 'volumes', kind: 'network' | 'volume'): Row[] => !d?.[section]?.length ? [] : [{
		key: key(section), label: t(lang, section), icon: kind, children: d[section].map(x => ({
			key: key(kind, x.name), label: x.name, icon: kind, faint: !x.services.length, note: String(x.services.length), title: words(x.title, lang), target: { conn, kind, id: x.name } })) }]
	const domain: Row[] = [{ key: key('services'), label: t(lang, 'services'), icon: 'services', note: services.length ? `${running}/${services.length}` : undefined, open: true, search: true,
		target: { conn, kind: 'services' }, children: services.filter(s => found(s, search, lang)).sort((a, b) => a.name.localeCompare(b.name)).map(service) }, ...users('volumes', 'volume')]
	const infrastructure: Row[] = []
	if (d?.observability) {
		infrastructure.push({ key: key('deployTool'), label: t(lang, 'deployTool'), icon: 'deployTool', note: d.deployTool?.adapter ?? '—', target: { conn, kind: 'deployTool' } })
	}
	if (d?.observability?.length) {
		infrastructure.push({ key: key('observability'), label: t(lang, 'observability'), icon: 'signal', open: true, children: d.observability.map(s => ({
			key: key('signal', s.signal, s.name), label: t(lang, s.signal), icon: 'signal' as const, note: s.name, title: `${s.name} · ${s.adapter}`, target: { conn, kind: 'signal' as const, id: `${s.signal}/${s.name}` } })) })
	}
	infrastructure.push(...users('networks', 'network'))
	// what a machine is called depends on its platform
	const kubernetes = new Set(d?.deployTool?.adapter === 'kubernetes' ? [d.deployTool.name] : [])
	const machines = data.hosts?.hosts ?? []
	const several = new Set(machines.map(h => h.platform)).size > 1
	for (const [name, list] of [['hosts', machines.filter(h => !kubernetes.has(h.platform))], ['nodes', machines.filter(h => kubernetes.has(h.platform))]] as [TextKey, typeof machines][]) {
		if (!list.length) continue
		infrastructure.push({ key: key(name), label: t(lang, name), icon: 'host', note: String(list.length), target: { conn, kind: 'hosts', id: name }, children: list.map(({ platform, host }) => ({
			key: key('host', platform, host.name), label: host.name, icon: 'host', state: HOST_STATE[host.state] ?? 'unknown', note: several ? platform : undefined, title: [host.name, platform, host.os].filter(Boolean).join(' · '),
			target: { conn, kind: 'host', id: `${platform}/${host.name}` } })) })
	}
	const rows: Row[] = [{ key: key('domain'), label: t(lang, 'domain'), icon: 'domain', open: true, children: domain }]
	if (infrastructure.length) rows.push({ key: key('infrastructure'), label: t(lang, 'infrastructure'), icon: 'infrastructure', open: true, children: infrastructure })
	if (data.views?.length) {
		rows.push({ key: key('views'), label: t(lang, 'views'), icon: 'view', open: true, children: data.views.map(v => ({
			key: key('view', v.name), label: words(v.title, lang) || v.name, icon: 'view', title: [v.name, words(v.description, lang)].filter(Boolean).join('\n'),
			note: v.default ? t(lang, 'byDefault') : undefined, target: { conn, kind: 'view', id: v.name } })) })
	}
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
