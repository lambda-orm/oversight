// The graph's automatic arrangement (no DOM; tested with node --test): one lane per layer, in the catalog's order (or the
// layout's `layers`), going right (columns) or down (rows); inside a lane the nodes ordered so links cross as little as
// possible (a few barycenter sweeps), wrapped into sub-columns when a lane has many. A saved layout's places win node by
// node; each lane is then fitted around its nodes, wherever they are.
import type { Topology, TopologyLayout } from './types.ts'

export const NODE_W = 196
export const NODE_H = 56
const GAP_LANES = 110
const GAP_SUB = 36
const GAP_NODES = 22
const LANE_HEAD = 34
const LANE_PAD = 16
const PER_LINE = 8

export interface Lane { id: string, x: number, y: number, width: number, height: number, members: string[] }
export interface Arrangement { positions: Record<string, [number, number]>, lanes: Lane[] }

/** The lanes and their members in order: the layout's `layers` first, then the catalog's, nodes with no layer last */
export const lanesOf = (topology: Topology, layout: TopologyLayout = {}): [string, string[]][] => {
	const hidden = new Set(layout.hidden ?? [])
	const known = [...topology.layers].sort((a, b) => a.order - b.order).map(l => l.id)
	const order = [...(layout.layers ?? []).filter(l => known.includes(l)), ...known.filter(l => !(layout.layers ?? []).includes(l)), '']
	const byLane = new Map<string, string[]>(order.map(l => [l, []]))
	for (const n of [...topology.nodes].sort((a, b) => (a.group ?? '').localeCompare(b.group ?? '') || a.name.localeCompare(b.name))) {
		if (hidden.has(n.id)) continue
		const lane = n.layer && byLane.has(n.layer) ? n.layer : ''
		byLane.get(lane)!.push(n.id)
	}
	return order.map(l => [l, byLane.get(l)!] as [string, string[]]).filter(([, m]) => m.length)
}

/** Orders each lane's nodes by the mean place of what they're linked to in the other lanes (four sweeps, lane by lane) */
const untangle = (lanes: [string, string[]][], topology: Topology) => {
	const neighbours = new Map<string, string[]>()
	for (const r of topology.relations) {
		if (r.from === r.to) continue
		neighbours.set(r.from, [...neighbours.get(r.from) ?? [], r.to])
		neighbours.set(r.to, [...neighbours.get(r.to) ?? [], r.from])
	}
	const place = new Map<string, number>()
	const index = () => {
		for (const [, members] of lanes) members.forEach((id, i) => place.set(id, members.length > 1 ? i / (members.length - 1) : 0.5))
	}
	index()
	const laneOf = new Map(lanes.flatMap(([l, m]) => m.map(id => [id, l] as [string, string])))
	for (let sweep = 0; sweep < 4; sweep++) {
		for (const [lane, members] of lanes) {
			const score = new Map(members.map((id, i) => {
				const others = (neighbours.get(id) ?? []).filter(o => laneOf.has(o) && laneOf.get(o) !== lane)
				return [id, others.length ? others.reduce((s, o) => s + place.get(o)!, 0) / others.length : i / Math.max(1, members.length - 1)]
			}))
			members.sort((a, b) => score.get(a)! - score.get(b)!)
			// each lane against the others as they are now (all at once, two lanes would keep swapping)
			index()
		}
	}
}

/** Where every node goes and the lanes around them */
export const arrange = (topology: Topology, layout: TopologyLayout = {}): Arrangement => {
	const down = layout.direction === 'down'
	const lanes = lanesOf(topology, layout)
	untangle(lanes, topology)
	const positions: Record<string, [number, number]> = {}
	let offset = 0
	for (const [, members] of lanes) {
		const lines = Math.ceil(members.length / PER_LINE)
		const perLine = Math.ceil(members.length / lines)
		members.forEach((id, i) => {
			const line = Math.floor(i / perLine)
			const k = i % perLine
			const across = LANE_PAD + LANE_HEAD + k * ((down ? NODE_W : NODE_H) + GAP_NODES)
			const along = offset + LANE_PAD + line * ((down ? NODE_H : NODE_W) + GAP_SUB)
			positions[id] = down ? [across - LANE_HEAD + 120, along] : [along, across]
		})
		offset += 2 * LANE_PAD + lines * (down ? NODE_H : NODE_W) + (lines - 1) * GAP_SUB + GAP_LANES
	}
	for (const [id, p] of Object.entries(layout.nodes ?? {})) {
		if (id in positions && Array.isArray(p) && p.length === 2 && p.every(Number.isFinite)) positions[id] = [p[0], p[1]]
	}
	return { positions, lanes: lanes.map(([id, members]) => ({ id, members, ...fit(members, positions, down) })) }
}

/** A lane's box around its nodes: its title above them (right) or to their left (down) */
export const fit = (members: string[], positions: Record<string, [number, number]>, down = false) => {
	const xs = members.map(id => positions[id][0])
	const ys = members.map(id => positions[id][1])
	const x0 = Math.min(...xs) - LANE_PAD - (down ? 120 - LANE_PAD : 0)
	const y0 = Math.min(...ys) - LANE_PAD - (down ? 0 : LANE_HEAD)
	return { x: x0, y: y0, width: Math.max(...xs) + NODE_W + LANE_PAD - x0, height: Math.max(...ys) + NODE_H + LANE_PAD - y0 }
}

/** A link's key in a layout: `from>to` */
export const linkKey = (from: string, to: string) => `${from}>${to}`
