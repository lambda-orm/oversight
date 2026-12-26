// Who calls whom, as a drawing: pure helpers (no DOM). Each one in the column after the ones that call it.
import type { Call, Party } from './types.ts'

/** What tells one from another: the service of the domain, or its name in the trace; empty, nobody known */
export const partyKey = (p: Party): string => p.id ?? p.name ?? ''

export interface CallNode { key: string, party: Party, x: number, y: number }
export interface CallEdge { call: Call, from: CallNode, to: CallNode, path: string, labelX: number, labelY: number }
export interface CallMap { nodes: CallNode[], edges: CallEdge[], width: number, height: number }

export const NODE = { width: 156, height: 34 }
const GAP = { x: 176, y: 22 }
const MARGIN = 10

/** The parties by columns: the ones nobody calls, then the ones they call. A loop doesn't push them on for ever. */
export const columnsOf = (calls: Call[]): Party[][] => {
	const parties = new Map<string, Party>()
	for (const c of calls) for (const p of [c.from, c.to]) if (!parties.has(partyKey(p))) parties.set(partyKey(p), p)
	const next = new Map<string, string[]>()
	for (const c of calls) next.set(partyKey(c.from), [...next.get(partyKey(c.from)) ?? [], partyKey(c.to)])
	const column = new Map<string, number>([...parties.keys()].map(k => [k, 0]))
	const push = (key: string, at: number, path: Set<string>) => {
		if (path.has(key)) return
		if (at > column.get(key)!) column.set(key, at)
		else if (at) return
		const now = new Set(path).add(key)
		for (const to of next.get(key) ?? []) push(to, column.get(key)! + 1, now)
	}
	const called = new Set(calls.map(c => partyKey(c.to)))
	const first = [...parties.keys()].filter(k => !called.has(k))
	// all call each other: from the first one seen
	for (const key of first.length ? first : [...parties.keys()].slice(0, 1)) push(key, 0, new Set())
	const out: Party[][] = []
	for (const [key, party] of parties) (out[column.get(key)!] ??= []).push(party)
	return out.filter(Boolean)
}

/** Places and links, in the units of the drawing */
export const mapOf = (calls: Call[]): CallMap => {
	const columns = columnsOf(calls)
	const tall = (n: number) => n * NODE.height + (n - 1) * GAP.y
	const height = Math.max(0, ...columns.map(c => tall(c.length))) + MARGIN * 2
	const nodes = columns.flatMap((column, i) => column.map((party, j): CallNode => ({
		key: partyKey(party), party,
		x: MARGIN + i * (NODE.width + GAP.x),
		y: (height - tall(column.length)) / 2 + j * (NODE.height + GAP.y)
	})))
	const at = new Map(nodes.map(n => [n.key, n]))
	const edges = calls.map((call): CallEdge => {
		const from = at.get(partyKey(call.from))!
		const to = at.get(partyKey(call.to))!
		const back = to.x <= from.x
		const x1 = back ? from.x : from.x + NODE.width
		const x2 = back ? to.x + NODE.width : to.x
		const y1 = from.y + NODE.height / 2 + (back ? 8 : 0)
		const y2 = to.y + NODE.height / 2 + (back ? 8 : 0)
		// where fewer of them meet: at the end of the ones that part, at the start of the ones that come together
		const parting = calls.filter(c => partyKey(c.from) === from.key).length >= calls.filter(c => partyKey(c.to) === to.key).length
		const at01 = parting ? 0.74 : 0.26
		const along = (a: number, b: number, c: number, d: number) => (1 - at01) ** 3 * a + 3 * (1 - at01) ** 2 * at01 * b + 3 * (1 - at01) * at01 ** 2 * c + at01 ** 3 * d
		const bend = Math.max(36, Math.abs(x2 - x1) / 2) * (back ? -1 : 1)
		return { call, from, to, path: `M${x1},${y1} C${x1 + bend},${y1} ${x2 - bend},${y2} ${x2},${y2}`, labelX: along(x1, x1 + bend, x2 - bend, x2), labelY: along(y1, y1, y2, y2) }
	})
	return { nodes, edges, height, width: columns.length * NODE.width + Math.max(0, columns.length - 1) * GAP.x + MARGIN * 2 }
}
