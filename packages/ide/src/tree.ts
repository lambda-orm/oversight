// The tree of a connection: what its oversight defines and what there is, in the order of the scenario (docs/OVERSIGHT.md
// §4.9): the services by layer, the views, the sources, the stages and the hosts, or nodes of kubernetes. No DOM: tested with
// node --test.
import { entriesOf, type Protocol } from './transport.ts'
import type { Definition, Hosts, Status, Text, Topology, View } from '@lambdaorm/oversight-ui'
import { type Lang, type TextKey, t } from './texts.ts'

export type Kind = 'services' | 'service' | 'view' | 'source' | 'stage' | 'hosts' | 'host' | 'open' | 'network' | 'volume'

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

export type RowIcon = 'services' | 'group' | 'service' | 'view' | 'source' | 'stage' | 'host' | 'open' | 'network' | 'volume'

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
	/** Unfolded until the person folds it */
	open?: boolean
}

export const words = (text: Text | null | undefined, lang: string): string => {
	if (text == null) return ''
	return typeof text === 'string' ? text : text[lang] ?? text.en ?? Object.values(text)[0] ?? ''
}

export const PROTOCOL: Record<Protocol, string> = { http: 'HTTP', sse: 'SSE', websocket: 'WebSocket', mcp: 'MCP' }
const HOST_STATE: Record<string, string> = { ready: 'running', notReady: 'blocked' }

export const treeOf = (conn: string, data: Data, lang: Lang): Row[] => {
	const key = (...parts: string[]) => [conn, ...parts].join('|')
	const rows: Row[] = []
	const services = data.status?.services ?? []
	const running = services.filter(s => s.workload.state === 'running').length
	const service = (s: Status['services'][number]): Row => ({
		key: key('service', s.id), label: s.name, icon: 'service', state: s.workload.state, target: { conn, kind: 'service', id: s.id },
		title: [s.id, words(s.description, lang)].filter(Boolean).join('\n'),
		children: entriesOf(s).map(e => ({ key: key('open', s.id, e.name), label: e.name, icon: 'open' as const, note: PROTOCOL[e.protocol], title: `${PROTOCOL[e.protocol]} · ${e.url}`,
			target: { conn, kind: 'open' as const, id: `${s.id}#${e.name}` } }))
	})
	const layerOf = new Map(data.topology?.nodes.map(n => [n.id, n.layer ?? '']))
	const layers = [...data.topology?.layers ?? []].sort((a, b) => a.order - b.order)
	const inLayer = (id: string) => services.filter(s => (layerOf.get(s.id) ?? '') === id)
	const known = new Set(layers.map(l => l.id))
	const groups: Row[] = layers.map(l => ({ key: key('layer', l.id), label: words(l.name, lang) || l.id, icon: 'group' as const, open: true, children: inLayer(l.id).map(service) }))
		.filter(g => g.children.length)
	const loose = services.filter(s => !known.has(layerOf.get(s.id) ?? '')).map(service)
	rows.push({ key: key('services'), label: t(lang, 'services'), icon: 'services', note: services.length ? `${running}/${services.length}` : undefined, open: true,
		target: { conn, kind: 'services' }, children: [...groups, ...loose] })
	if (data.views?.length) {
		rows.push({ key: key('views'), label: t(lang, 'views'), icon: 'view', open: true, children: data.views.map(v => ({
			key: key('view', v.name), label: words(v.title, lang) || v.name, icon: 'view', title: [v.name, words(v.description, lang)].filter(Boolean).join('\n'),
			note: v.default ? t(lang, 'byDefault') : undefined, target: { conn, kind: 'view', id: v.name } })) })
	}
	const d = data.definition
	if (d?.sources.length) {
		rows.push({ key: key('sources'), label: t(lang, 'sources'), icon: 'source', children: (['deployment', 'observability'] as const).map(kind => ({
			key: key('sources', kind), label: t(lang, kind), icon: 'group' as const, open: true, children: d.sources.filter(s => s.kind === kind).sort((a, b) => Number(b.active) - Number(a.active)).map(s => ({
				key: key('source', s.name), label: s.name, icon: 'source' as const, faint: !s.active, note: s.signals.join(', ') || (s.adapter !== s.name ? s.adapter : undefined), title: `${s.name} · ${s.adapter}${s.active ? '' : ` · ${t(lang, 'notInStage')}`}`,
				target: { conn, kind: 'source' as const, id: s.name } })) })).filter(g => g.children.length) })
	}
	if (d?.stages.length) {
		rows.push({ key: key('stages'), label: t(lang, 'stages'), icon: 'stage', children: d.stages.map(s => ({
			key: key('stage', s.name), label: s.name, icon: 'stage', faint: !s.active, note: s.active ? t(lang, 'active') : undefined, title: words(s.title, lang), target: { conn, kind: 'stage', id: s.name } })) })
	}
	for (const [section, kind, all] of [['networks', 'network', d?.networks], ['volumes', 'volume', d?.volumes]] as const) {
		if (!all?.length) continue
		rows.push({ key: key(section), label: t(lang, section), icon: kind, children: all.map(x => ({
			key: key(kind, x.name), label: x.name, icon: kind, faint: !x.services.length, note: String(x.services.length), title: words(x.title, lang), target: { conn, kind, id: x.name } })) })
	}
	// what a machine is called depends on its platform
	const kubernetes = new Set(d?.platforms.filter(p => p.adapter === 'kubernetes').map(p => p.name))
	const machines = data.hosts?.hosts ?? []
	const several = new Set(machines.map(h => h.platform)).size > 1
	for (const [name, list] of [['hosts', machines.filter(h => !kubernetes.has(h.platform))], ['nodes', machines.filter(h => kubernetes.has(h.platform))]] as [TextKey, typeof machines][]) {
		if (!list.length) continue
		rows.push({ key: key(name), label: t(lang, name), icon: 'host', note: String(list.length), target: { conn, kind: 'hosts', id: name }, children: list.map(({ platform, host }) => ({
			key: key('host', platform, host.name), label: host.name, icon: 'host', state: HOST_STATE[host.state] ?? 'unknown', note: several ? platform : undefined, title: [host.name, platform, host.os].filter(Boolean).join(' · '),
			target: { conn, kind: 'host', id: `${platform}/${host.name}` } })) })
	}
	return rows
}

/** The rows seen, in their order, each with its depth: the ones of what is folded aren't */
export const visible = (rows: Row[], folded: Record<string, boolean>, level = 0): { row: Row, level: number, open?: boolean }[] => rows.flatMap(row => {
	const open = row.children?.length ? !(folded[row.key] ?? !row.open) : undefined
	return [{ row, level, open }, ...open ? visible(row.children!, folded, level + 1) : []]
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
