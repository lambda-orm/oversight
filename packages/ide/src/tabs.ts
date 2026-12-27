// The open tabs, without DOM: which there are and which one is shown.
import { type Target, keyOf } from './tree.ts'

/** The one of the preferences: of the application, not of a connection */
export const PREFERENCES: Target = { conn: '', kind: 'preferences' }

export interface Tabs { list: Target[], active?: string }

export const open = (tabs: Tabs, target: Target): Tabs => {
	const key = keyOf(target)
	return { list: tabs.list.some(x => keyOf(x) === key) ? tabs.list : [...tabs.list, target], active: key }
}

/** Without some of them; if the one shown goes, the next one is, else the one before */
export const close = (tabs: Tabs, gone: (target: Target) => boolean): Tabs => {
	const list = tabs.list.filter(x => !gone(x))
	if (list.some(x => keyOf(x) === tabs.active)) return { list, active: tabs.active }
	const at = tabs.list.findIndex(x => keyOf(x) === tabs.active)
	const next = tabs.list.slice(at + 1).find(x => !gone(x)) ?? tabs.list.slice(0, Math.max(at, 0)).reverse().find(x => !gone(x))
	return { list, active: next && keyOf(next) }
}

const KINDS = new Set(['services', 'service', 'view', 'source', 'signal', 'hosts', 'host', 'open', 'network', 'volume', 'define'])

/** What was kept in the browser, if it is still of a connection there is or of the application */
export const restored = (kept: unknown, connections: string[]): Tabs => {
	const { list, active } = (kept ?? {}) as Partial<Tabs>
	if (!Array.isArray(list)) return { list: [], active: undefined }
	const good = list.filter(x => x && (keyOf(x) === keyOf(PREFERENCES) || (KINDS.has(x.kind) && connections.includes(x.conn))))
	return { list: good, active: good.some(x => keyOf(x) === active) ? active : good[0] && keyOf(good[0]) }
}
