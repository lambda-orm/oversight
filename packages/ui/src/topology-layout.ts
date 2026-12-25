// Where the graph's nodes go (no DOM; tested with node --test): a lane per layer, in the catalog's order (or the layout's
// `layers`), on the grid of topology-grid.ts — the layout's, or the lanes side by side (`direction: down`: one under
// another) — and inside a lane the nodes ordered so links cross as little as possible (a few barycenter sweeps). A
// node's place in a layout with a grid is from the corner of its lane, so it goes with it. A layout with places and no
// grid (as they were saved until 0.4) has them from the corner of the drawing, and each lane is fitted around its nodes.
import { boxOf, type Grid, gridFor, NODE_H, NODE_W, placesIn, shapeOf, uniform } from './topology-grid.ts'
import type { Topology, TopologyLayout } from './types.ts'

export { NODE_H, NODE_W }
const GAP_LANES = 110
const GAP_SUB = 36
const GAP_NODES = 22
const LANE_HEAD = 34
const LANE_PAD = 16
const PER_LINE = 8

/** The bends that a link takes by itself, by its key */
export type Routes = Record<string, [number, number][]>
export interface Lane { id: string, x: number, y: number, width: number, height: number, members: string[] }
/** `grid`: the one it follows; none when the places are the ones of a layout without it */
export interface Arrangement { positions: Record<string, [number, number]>, lanes: Lane[], grid?: Grid, routes: Routes }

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

const isPlace = (p: unknown): p is [number, number] => Array.isArray(p) && p.length === 2 && p.every(Number.isFinite)

/** How many nodes each lane has */
export const countsOf = (lanes: { id: string, members: string[] }[]): Record<string, number> => Object.fromEntries(lanes.map(l => [l.id, l.members.length]))

/** Where every node goes and the lanes around them */
export const arrange = (topology: Topology, layout: TopologyLayout = {}): Arrangement => {
	const lanes = lanesOf(topology, layout)
	untangle(lanes, topology)
	if (!layout.grid && Object.keys(layout.nodes ?? {}).length) return free(lanes, layout)
	const counts = countsOf(lanes.map(([id, members]) => ({ id, members })))
	const ids = lanes.map(([id]) => id)
	const grid = layout.grid ? gridFor(layout.grid, ids, counts) : uniform(ids, counts, layout.direction === 'down' ? 'horizontal' : 'vertical')
	const positions: Record<string, [number, number]> = {}
	const boxes = lanes.map(([id, members]) => {
		const cell = grid[id]
		const box = boxOf(cell, shapeOf(cell, members.length).h)
		placesIn(cell, members.length).forEach((place, i) => {
			const own = layout.nodes?.[members[i]]
			// one moved by hand stays inside its lane, whatever its size now
			const [x, y] = isPlace(own) ? [Math.min(Math.max(own[0], 0), box.width - NODE_W), Math.min(Math.max(own[1], LANE_HEAD), box.height - NODE_H)] : place
			positions[members[i]] = [box.x + x, box.y + y]
		})
		return { id, members, ...box }
	})
	return { positions, lanes: boxes, grid, routes: around(boxes, positions, topology) }
}

/**
 * Within a lane, a link to a service of the same line (or column) that has others in between goes round them, over the line
 * (or by the left of the column), each one at its own distance: straight, it would go through them.
 */
const around = (lanes: Lane[], positions: Record<string, [number, number]>, topology: Topology): Routes => {
	const routes: Routes = {}
	const size = [NODE_W, NODE_H]
	for (const lane of lanes) {
		for (const along of [0, 1]) {
			const across = 1 - along
			const level = (a: string, b: string) => Math.abs(positions[a][across] - positions[b][across]) < size[across] / 2
			const links = new Map<string, { from: string, to: string, room: number, edge: number, length: number }>()
			for (const { from, to } of topology.relations) {
				if (from === to || !lane.members.includes(from) || !lane.members.includes(to) || !level(from, to)) continue
				const [a, b] = [positions[from][along], positions[to][along]].sort((x, y) => x - y)
				const between = lane.members.filter(m => m !== from && m !== to && level(from, m) && positions[m][along] > a && positions[m][along] < b)
				if (!between.length) continue
				const edge = Math.min(...[from, to, ...between].map(m => positions[m][across]))
				// as far as the line before, or the border of the lane
				const before = lane.members.map(m => positions[m][across] + size[across]).filter(end => end <= edge)
				links.set(linkKey(from, to), { from, to, edge, room: edge - Math.max(along ? lane.x : lane.y, ...before), length: b - a })
			}
			for (const edge of new Set([...links.values()].map(l => l.edge))) {
				const line = [...links].filter(([, l]) => l.edge === edge).sort(([, a], [, b]) => a.length - b.length)
				line.forEach(([key, l], i) => {
					const at = Math.round(edge - (i + 1) * l.room / (line.length + 1))
					routes[key] = [l.from, l.to].map(id => { const middle = positions[id][along] + size[along] / 2; return along ? [at, middle] : [middle, at] })
				})
			}
		}
	}
	return routes
}

/** A layout without a grid: its places, and what it doesn't have as a lane after another */
const free = (lanes: [string, string[]][], layout: TopologyLayout): Arrangement => {
	const down = layout.direction === 'down'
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
		if (id in positions && isPlace(p)) positions[id] = [p[0], p[1]]
	}
	return { positions, lanes: lanes.map(([id, members]) => ({ id, members, ...fit(members, positions, down) })), routes: {} }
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
