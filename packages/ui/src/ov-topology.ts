// <ov-topology>: the services as a graph (docs/OVERSIGHT.md §12), drawn with JointJS (MPL-2.0) from what the scenario
// says — a group per layer, a node per service (its state's LED, its class), a link per relation coloured by the state of
// what it needs — on a grid of 12 columns (topology-grid.ts): the one of the view's layout in oversight
// (`/v1/layouts/{view}`) or, without it, the groups side by side. With the `layout` permission the person can edit it:
// drag a group to its place, drag its corner to give it more columns or rows, turn it (its services side by side or one
// under another), the same in a form; drag a service inside its group, bend links (drag a link; double-click a bend to
// remove it); undo, redo, save. Wheel zooms around the pointer, dragging the background pans; a PNG of the whole graph.
// Properties: api, getToken, lang, pollInterval (ms; the states), view (default `layers`), selected, barless (its tools
// are only given in the event `ov-tools`, to a bar out of it). Events: ov-select (detail: the ServiceStatus, or
// undefined), ov-tools (detail: the tools it offers now), ov-error.
import { LitElement, css, html, nothing } from 'lit'
import { dia, linkTools, shapes } from '@joint/core'
import { createClient, lookOf, type OversightError, type TokenSource } from './client.ts'
import { COLORS } from './colors.ts'
import { textOf } from './text.ts'
import { icon } from './icons.ts'
import { followRoom } from './room.ts'
import { t, type TextKey } from './texts.ts'
import './ov-toolbar.ts'
import type { Tools } from './ov-toolbar.ts'
import { COLUMN_W, HEAD, COLUMNS, type Grid, type GroupCell, MIN_H, MIN_W, ROW_H, rowsOf, settle, shapeOf, uniform } from './topology-grid.ts'
import { type Arrangement, arrange, countsOf, fit, linkKey, NODE_H, NODE_W } from './topology-layout.ts'
import type { ServiceStatus, State, Topology, TopologyLayout, Whoami } from './types.ts'

const MIN_SCALE = 0.15
const MAX_SCALE = 2.5
const LANE_PREFIX = 'lane:'
const GRID = 'grid'
const FONT = 'system-ui, sans-serif'

const OvNode = dia.Element.define('oversight.Node', {
	size: { width: NODE_W, height: NODE_H },
	attrs: {
		root: { cursor: 'pointer' },
		body: { width: 'calc(w)', height: 'calc(h)', rx: 9, ry: 9, strokeWidth: 1.4 },
		label: { x: 14, y: 'calc(0.5*h-8)', fontSize: 13, fontWeight: 600, fontFamily: FONT, textVerticalAnchor: 'middle', textAnchor: 'start' },
		sub: { x: 14, y: 'calc(0.5*h+10)', fontSize: 11, fontFamily: FONT, textVerticalAnchor: 'middle', textAnchor: 'start' },
		led: { cx: 'calc(w-14)', cy: 14, r: 5.5, strokeWidth: 2 },
		classBg: { x: 'calc(w-40)', y: 'calc(h-21)', width: 30, height: 14, rx: 7, ry: 7, strokeWidth: 1 },
		classText: { x: 'calc(w-25)', y: 'calc(h-14)', fontSize: 10, fontWeight: 700, fontFamily: FONT, textVerticalAnchor: 'middle', textAnchor: 'middle' }
	}
}, {
	markup: [
		{ tagName: 'rect', selector: 'body' }, { tagName: 'text', selector: 'label' }, { tagName: 'text', selector: 'sub' },
		{ tagName: 'circle', selector: 'led' }, { tagName: 'rect', selector: 'classBg' }, { tagName: 'text', selector: 'classText' }
	]
})

const OvLane = dia.Element.define('oversight.Lane', {
	z: -1,
	attrs: {
		root: { cursor: 'default' },
		body: { width: 'calc(w)', height: 'calc(h)', rx: 12, ry: 12, strokeWidth: 1.2, strokeDasharray: '6 4' },
		label: { x: 14, y: 18, fontSize: 12, fontWeight: 700, fontFamily: FONT, textVerticalAnchor: 'middle', textAnchor: 'start', letterSpacing: 0.6 },
		// only while it is edited: how its services go (turned with a click) and the corner that sizes it
		turn: { display: 'none', cursor: 'pointer' },
		turnHit: { x: 'calc(w-34)', y: 6, width: 26, height: 24, rx: 4, ry: 4, fill: 'transparent' },
		turnIcon: { fill: 'none', strokeWidth: 1.5, pointerEvents: 'none' },
		size: { display: 'none', cursor: 'nwse-resize' },
		sizeHit: { x: 'calc(w-26)', y: 'calc(h-26)', width: 26, height: 26, fill: 'transparent' },
		sizeIcon: { d: 'M calc(w-18) calc(h-6) L calc(w-6) calc(h-18) M calc(w-11) calc(h-6) L calc(w-6) calc(h-11)', fill: 'none', strokeWidth: 2, strokeLinecap: 'round', pointerEvents: 'none' }
	}
}, {
	markup: [
		{ tagName: 'rect', selector: 'body' }, { tagName: 'text', selector: 'label' },
		{ tagName: 'g', selector: 'turn', children: [{ tagName: 'title', selector: 'turnTitle' }, { tagName: 'rect', selector: 'turnHit' }, { tagName: 'path', selector: 'turnIcon' }] },
		{ tagName: 'g', selector: 'size', children: [{ tagName: 'title', selector: 'sizeTitle' }, { tagName: 'rect', selector: 'sizeHit' }, { tagName: 'path', selector: 'sizeIcon' }] }
	]
})

/** The icon of how the services of a group go: a box in columns (vertical) or in lines (horizontal), at its corner */
const turnIcon = (direction: GroupCell['direction']) => 'M calc(w-28) 11 H calc(w-14) V 25 H calc(w-28) Z ' + (direction === 'vertical'
	? 'M calc(w-23.3) 11 V 25 M calc(w-18.7) 11 V 25'
	: 'M calc(w-28) 15.7 H calc(w-14) M calc(w-28) 20.3 H calc(w-14)')

/** The columns of the grid, behind everything while it is edited */
const OvGrid = dia.Element.define('oversight.Grid', {
	z: -2,
	attrs: { root: { pointerEvents: 'none' }, bands: { stroke: 'none' }, lines: { fill: 'none', strokeWidth: 1, strokeDasharray: '2 5' } }
}, { markup: [{ tagName: 'path', selector: 'bands' }, { tagName: 'path', selector: 'lines' }] })

const cellNamespace = { ...shapes, oversight: { Node: OvNode, Lane: OvLane, Grid: OvGrid } }

const isNode = (id: dia.Cell.ID) => id !== GRID && !String(id).startsWith(LANE_PREFIX)
/** A place from the corner of its group, without leaving it */
const inside = (x: number, y: number, box: { x: number, y: number, width: number, height: number }): [number, number] =>
	[Math.round(Math.min(Math.max(x - box.x, 0), box.width - NODE_W)), Math.round(Math.min(Math.max(y - box.y, HEAD), box.height - NODE_H))]
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)

export class OvTopology extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		view: { type: String },
		selected: { type: String },
		getToken: { attribute: false },
		barless: { type: Boolean },
		editing: { state: true },
		draft: { state: true },
		zoom: { state: true },
		canEdit: { state: true },
		error: { state: true },
		notice: { state: true }
	}

	api = ''
	lang = 'en'
	pollInterval = 10000
	view = 'layers'
	selected?: string
	getToken?: TokenSource
	barless = false
	editing = false
	/** The layout as it is being edited: what is drawn */
	private draft: TopologyLayout = {}
	private past: TopologyLayout[] = []
	private future: TopologyLayout[] = []
	private zoom = 1
	canEdit = false
	error?: string
	notice?: string

	private topology?: Topology
	private saved?: TopologyLayout
	private arranged?: Arrangement
	private services = new Map<string, ServiceStatus>()
	private graph?: dia.Graph
	private paper?: dia.Paper
	private programmatic = false
	private userMoved = false
	private timer?: ReturnType<typeof setTimeout>
	private cleanup: (() => void)[] = []

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		button { font: inherit; font-size: 13px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 3px 10px; cursor: pointer; }
		.stage { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; }
		.stage.editing { grid-template-columns: minmax(0, 1fr) 264px; }
		.groups { height: 0; min-height: 100%; overflow: auto; font-size: 13px; }
		.groups fieldset { margin: 0 0 8px; padding: 6px 10px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; min-width: 0; }
		.groups legend { padding: 0 4px; font-weight: 600; }
		.pair { display: flex; gap: 4px; }
		.pair button { display: inline-flex; flex: 1; align-items: center; justify-content: center; gap: 6px; padding: 4px 6px; font-size: 12px; }
		.pair button[aria-pressed=true] { border-color: var(--ov-accent, #2f6fde); color: var(--ov-accent, #2f6fde); }
		.numbers { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 6px; margin-top: 8px; }
		.numbers label { font-size: 11px; color: var(--ov-muted, #6b7785); }
		.numbers input { width: 100%; box-sizing: border-box; padding: 3px 4px; font: inherit; font-size: 13px; color: var(--ov-fg, #1f2933); background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; }
		@media (max-width: 900px) { .stage.editing { grid-template-columns: minmax(0, 1fr); } .groups { height: auto; min-height: 0; } }
		.hint { font-size: 12px; color: var(--ov-muted, #6b7785); }
		.canvas { position: relative; height: var(--ov-topology-height, var(--ov-room, 70vh)); min-height: 380px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; overflow: hidden; cursor: grab; background: var(--ov-bg, #fff); }
		.canvas > div { width: 100%; height: 100%; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		.legend { display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 12px; color: var(--ov-muted, #6b7785); margin-top: 6px; }
		.legend i { display: inline-block; width: 9px; height: 9px; border-radius: 50%; margin-right: 4px; vertical-align: -1px; }
	`

	/** The colors are written in the drawing: with another theme in the page (its class, style or data-theme), they are taken again */
	private readonly themes = new MutationObserver(() => { this.tint(); this.paint() })

	override connectedCallback () {
		super.connectedCallback()
		this.themes.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] })
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		this.themes.disconnect()
		clearTimeout(this.timer)
		this.teardown()
	}

	private client () { return createClient(this.api, this.getToken) }

	/** The topology, the view's layout and who may arrange it; then the states, again every pollInterval */
	async load () {
		if (!this.api) return
		try {
			const client = this.client()
			const [topology, saved, who] = await Promise.all([
				client.topology(undefined, this.view), client.layout(lookOf(this.view).view!).catch(() => null), client.whoami().catch(() => ({ permissions: [] as string[] } as Whoami))
			])
			this.topology = topology
			this.saved = saved ?? undefined
			// as a role there are nodes that aren't seen: saving would lose where they were
			this.canEdit = who.permissions.includes('layout') && !lookOf(this.view).role
			this.error = undefined
			await this.updateComplete
			this.build()
			this.poll()
		} catch (e) {
			this.fail(e)
		}
	}

	private async poll () {
		clearTimeout(this.timer)
		try {
			const status = await this.client().status(undefined, this.view)
			this.services = new Map(status.services.map(s => [s.id, s]))
			this.paint()
		} catch (e) {
			this.fail(e)
		}
		if (this.pollInterval > 0 && this.isConnected) this.timer = setTimeout(() => this.poll(), this.pollInterval)
	}

	private fail (e: unknown) {
		this.error = (e as Error).message
		this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
	}

	/** The theme's colours: SVG attributes take no var(), so read them from the page */
	private color (name: string, fallback: string) {
		return getComputedStyle(this).getPropertyValue(name).trim() || fallback
	}

	private stateColor (state: State | undefined) {
		const s = state ?? 'unknown'
		return this.color(`--ov-${s}`, COLORS[s] ?? COLORS.unknown)
	}

	private laneName (id: string) {
		return id ? textOf(this.topology?.layers.find(x => x.id === id)?.name, this.lang) || id : t(this.lang, 'otherLayer')
	}

	private teardown () {
		for (const c of this.cleanup) c()
		this.cleanup = []
		this.paper?.remove()
		this.paper = undefined
		this.graph = undefined
	}

	/** Draws the graph: the lanes, the nodes where the layout or the arrangement puts them, the links with their bends */
	private build () {
		const topology = this.topology
		const host = this.renderRoot.querySelector('.canvas') as HTMLElement | null
		if (!topology || !host) return
		this.teardown()
		this.cleanup.push(followRoom(host, 380))
		const el = document.createElement('div')
		host.replaceChildren(el)
		const graph = new dia.Graph({}, { cellNamespace })
		const paper = new dia.Paper({
			el,
			model: graph,
			width: '100%',
			height: '100%',
			async: false,
			interactive: (view: dia.CellView) => this.editing && isNode(view.model.id) ? { elementMove: true, linkMove: false, labelMove: false } : false,
			background: { color: 'transparent' },
			cellViewNamespace: cellNamespace,
			defaultConnector: { name: 'rounded', args: { radius: 10 } }
		})
		this.graph = graph
		this.paper = paper
		this.draft = this.saved ?? {}
		this.past = []
		this.future = []
		const layout = this.draft
		const { positions, lanes, routes } = this.arranged = arrange(topology, layout)
		const muted = this.color('--ov-muted', '#6b7785')
		const border = this.color('--ov-border', '#d9dee4')
		const cells: dia.Cell[] = lanes.map(l => new OvLane({
			id: LANE_PREFIX + l.id,
			position: { x: l.x, y: l.y },
			size: { width: l.width, height: l.height },
			attrs: {
				body: { fill: muted, fillOpacity: 0.05, stroke: border },
				label: { text: this.laneName(l.id).toUpperCase(), fill: muted }
			}
		}))
		const drawn = new Set(Object.keys(positions))
		for (const n of topology.nodes) {
			if (!drawn.has(n.id)) continue
			const [x, y] = positions[n.id]
			cells.push(new OvNode({ id: n.id, z: 1, position: { x, y }, attrs: { label: { text: n.name } } }))
		}
		const seen = new Set<string>()
		for (const r of topology.relations) {
			const key = linkKey(r.from, r.to)
			if (r.from === r.to || seen.has(key) || !drawn.has(r.from) || !drawn.has(r.to)) continue
			seen.add(key)
			const vertices = layout.links?.[key]?.vertices ?? routes[key] ?? []
			cells.push(new shapes.standard.Link({
				id: key,
				z: 0,
				source: { id: r.from },
				target: { id: r.to },
				vertices: vertices.map(([x, y]) => ({ x, y })),
				attrs: { root: { title: `${r.from} → ${r.to}${r.label ? ` (${r.label})` : ''}` } },
				labels: r.label ? [{ position: 0.5, attrs: { text: { text: r.label, fontSize: 10, fontFamily: FONT }, rect: { rx: 3, ry: 3 } } }] : []
			}))
		}
		this.programmatic = true
		graph.resetCells(cells)
		this.programmatic = false
		const lanesFit = () => {
			const at: Record<string, [number, number]> = {}
			for (const e of graph.getElements()) if (isNode(e.id)) { const p = e.position(); at[String(e.id)] = [p.x, p.y] }
			for (const l of lanes) {
				const box = fit(l.members, at, layout.direction === 'down')
				graph.getCell(LANE_PREFIX + l.id)?.set({ position: { x: box.x, y: box.y }, size: { width: box.width, height: box.height } })
			}
		}
		graph.on('change:position', (cell: dia.Cell) => {
			// without a grid, a group goes with its services; with it, they stay in their group (kept when they are dropped)
			if (this.programmatic || !isNode(cell.id) || this.arranged?.grid) return
			this.programmatic = true
			lanesFit()
			this.programmatic = false
		})
		paper.on('link:mouseenter', (view: dia.LinkView) => {
			if (!this.editing || view.hasTools()) return
			view.addTools(new dia.ToolsView({ tools: [new linkTools.Vertices({ vertexAdding: true, redundancyRemoval: true, snapRadius: 10 })] }))
		})
		paper.on('link:mouseleave', (view: dia.LinkView) => view.removeTools())
		paper.on('element:pointerclick', (view: dia.ElementView) => {
			if (this.editing) return
			this.select(isNode(view.model.id) ? String(view.model.id) : undefined)
		})
		paper.on('element:pointerdown', (view: dia.ElementView, evt: dia.Event) => {
			const id = String(view.model.id)
			if (this.editing && id.startsWith(LANE_PREFIX)) this.grab(id.slice(LANE_PREFIX.length), evt)
		})
		paper.on('scale', () => { this.zoom = paper.scale().sx })
		// wheel: zoom around the pointer
		const zoomAt = (evt: dia.Event, x: number, y: number, delta: number) => {
			evt.preventDefault()
			this.userMoved = true
			this.zoomAround(x, y, delta > 0 ? 1.1 : 1 / 1.1)
		}
		paper.on('blank:mousewheel', (evt: dia.Event, x: number, y: number, delta: number) => { const p = paper.localToPaperPoint(x, y); zoomAt(evt, p.x, p.y, delta) })
		paper.on('cell:mousewheel', (_v: dia.CellView, evt: dia.Event, x: number, y: number, delta: number) => { const p = paper.localToPaperPoint(x, y); zoomAt(evt, p.x, p.y, delta) })
		// dragging the background pans; a click on it clears the selection
		let drag: { x: number, y: number, tx: number, ty: number, moved: boolean } | undefined
		paper.on('blank:pointerdown', (evt: dia.Event) => { const { tx, ty } = paper.translate(); drag = { x: evt.clientX ?? 0, y: evt.clientY ?? 0, tx, ty, moved: false } })
		const onMove = (e: PointerEvent) => {
			if (!drag) return
			const dx = e.clientX - drag.x
			const dy = e.clientY - drag.y
			if (Math.abs(dx) + Math.abs(dy) > 3) { drag.moved = true; this.userMoved = true }
			if (drag.moved) paper.translate(drag.tx + dx, drag.ty + dy)
		}
		const onUp = () => {
			if (drag && !drag.moved && !this.editing) this.select(undefined)
			drag = undefined
			// once JointJS has done with the pointer: what it moved or bent
			if (this.editing) setTimeout(() => this.keep())
		}
		window.addEventListener('pointermove', onMove)
		window.addEventListener('pointerup', onUp)
		window.addEventListener('dblclick', onUp)
		window.addEventListener('keydown', this.onKey)
		const ro = new ResizeObserver(() => { if (!this.userMoved) this.fit() })
		ro.observe(host)
		this.cleanup.push(() => { window.removeEventListener('pointermove', onMove); window.removeEventListener('pointerup', onUp); window.removeEventListener('dblclick', onUp); window.removeEventListener('keydown', this.onKey); ro.disconnect() })
		this.userMoved = false
		this.tint()
		this.paint()
		this.fit()
	}

	/** States: each node's LED, state line, class; each link by what it needs; the selection */
	private paint () {
		const graph = this.graph
		const topology = this.topology
		if (!graph || !topology) return
		const surface = this.color('--ov-bg', '#ffffff')
		const fg = this.color('--ov-fg', '#1f2933')
		const muted = this.color('--ov-muted', '#6b7785')
		const border = this.color('--ov-border', '#d9dee4')
		const accent = this.color('--ov-accent', '#2f6fde')
		const sel = this.selected
		const touches = new Set<string>()
		const stateOf = (id: string) => this.services.get(id)?.workload.state
		for (const n of topology.nodes) {
			const el = graph.getCell(n.id) as dia.Element | undefined
			if (!el) continue
			const state = stateOf(n.id)
			const bad = state === 'blocked' || state === 'missing' || state === 'degraded'
			const selected = n.id === sel
			el.attr({
				root: { cursor: this.editing ? 'move' : 'pointer', title: n.id },
				body: { fill: selected ? `color-mix(in srgb, ${accent} 12%, ${surface})` : surface, stroke: selected ? accent : bad ? this.stateColor(state) : border, strokeWidth: selected ? 2.4 : 1.4, opacity: n.inStage === false ? 0.35 : n.supervised ? 1 : 0.6 },
				label: { fill: fg },
				sub: { fill: bad ? this.stateColor(state) : muted, text: n.inStage === false ? t(this.lang, 'notInStage') : state ? t(this.lang, state) : (n.kind !== 'service' ? n.kind : '') },
				led: { opacity: n.inStage === false ? 0 : 1, fill: this.stateColor(state), stroke: surface },
				classBg: { display: n.criticality ? null : 'none', fill: surface, stroke: muted },
				classText: { display: n.criticality ? null : 'none', text: n.criticality ?? '', fill: muted }
			})
		}
		if (sel) for (const r of topology.relations) if (r.from === sel || r.to === sel) touches.add(linkKey(r.from, r.to))
		for (const link of graph.getLinks()) {
			const key = String(link.id)
			const to = key.slice(key.indexOf('>') + 1)
			const state = stateOf(to)
			const required = topology.relations.some(r => linkKey(r.from, r.to) === key && r.required)
			const stroke = state === 'running' ? this.color('--ov-link', muted) : state === undefined || state === 'unknown' ? border : required ? this.stateColor('blocked') : this.stateColor(state)
			const on = !sel || touches.has(key)
			link.attr({
				line: {
					stroke: on && sel ? accent : stroke,
					strokeWidth: on && sel ? 2.2 : 1.3,
					strokeDasharray: required ? null : '5 4',
					opacity: on ? 0.95 : 0.18,
					targetMarker: { type: 'path', d: 'M 8 -4 0 0 8 4 z', fill: on && sel ? accent : stroke, stroke: on && sel ? accent : stroke }
				}
			})
			if (link.labels().length) link.label(0, { attrs: { text: { fill: muted }, rect: { fill: surface, opacity: on ? 1 : 0.2 } } })
		}
	}

	private select (id: string | undefined) {
		this.selected = id
		this.paint()
		this.dispatchEvent(new CustomEvent('ov-select', { detail: id ? this.services.get(id) ?? { id } : undefined }))
	}

	override updated (changed: Map<string, unknown>) {
		if (changed.has('selected') && changed.get('selected') !== undefined) this.paint()
		this.dispatchEvent(new CustomEvent('ov-tools', { detail: this.tools() }))
	}

	private fit () {
		this.paper?.transformToFitContent({ padding: 24, maxScale: 1, verticalAlign: 'top', horizontalAlign: 'middle' })
	}

	private zoomAround (x: number, y: number, factor: number) {
		const paper = this.paper
		if (!paper) return
		const { sx } = paper.scale()
		const next = Math.min(MAX_SCALE, Math.max(MIN_SCALE, sx * factor))
		const { tx, ty } = paper.translate()
		const local = { x: (x - tx) / sx, y: (y - ty) / sx }
		paper.scale(next, next)
		paper.translate(x - local.x * next, y - local.y * next)
	}

	private zoomBy (factor: number) {
		const paper = this.paper
		if (!paper) return
		const { width, height } = paper.getComputedSize()
		this.userMoved = true
		this.zoomAround(width / 2, height / 2, factor)
	}

	/** Draws a layout: every group, service and bend to its place, without building the graph again */
	private place (layout: TopologyLayout) {
		const graph = this.graph
		if (!graph || !this.topology) return
		const { positions, lanes, routes } = this.arranged = arrange(this.topology, layout)
		this.programmatic = true
		for (const l of lanes) graph.getCell(LANE_PREFIX + l.id)?.set({ position: { x: l.x, y: l.y }, size: { width: l.width, height: l.height } })
		for (const [id, [x, y]] of Object.entries(positions)) (graph.getCell(id) as dia.Element | undefined)?.position(x, y)
		for (const link of graph.getLinks()) {
			const vertices = (layout.links?.[String(link.id)]?.vertices ?? routes[String(link.id)] ?? []).map(([x, y]) => ({ x, y }))
			if (vertices.length || link.vertices().length) link.vertices(vertices)
		}
		this.programmatic = false
		this.tint()
	}

	/** What is only there while it is edited: the grid, how each group goes, its corner */
	private tint () {
		const graph = this.graph
		const { lanes = [], grid } = this.arranged ?? {}
		if (!graph) return
		const accent = this.color('--ov-accent', '#2f6fde')
		const muted = this.color('--ov-muted', '#6b7785')
		for (const l of lanes) {
			const direction = grid?.[l.id]?.direction ?? 'vertical'
			graph.getCell(LANE_PREFIX + l.id)?.attr({
				root: { cursor: this.editing ? 'move' : 'default' },
				body: { stroke: this.editing ? muted : this.color('--ov-border', '#d9dee4') },
				turn: { display: this.editing ? null : 'none' },
				turnTitle: { text: t(this.lang, direction === 'vertical' ? 'toHorizontal' : 'toVertical') },
				turnIcon: { d: turnIcon(direction), stroke: accent },
				size: { display: this.editing ? null : 'none' },
				sizeTitle: { text: t(this.lang, 'resizeGroup') },
				sizeIcon: { stroke: accent }
			})
		}
		const old = graph.getCell(GRID)
		if (!this.editing || !grid) { old?.remove(); return }
		const height = (rowsOf(grid, countsOf(lanes)) + 1) * ROW_H
		const every = Array.from({ length: COLUMNS }, (_, i) => i * COLUMN_W)
		const back = old ?? new OvGrid({ id: GRID })
		back.set('size', { width: COLUMNS * COLUMN_W, height })
		back.attr({
			bands: { d: every.filter((_, i) => i % 2 === 0).map(x => `M ${x} 0 h ${COLUMN_W} v ${height} h ${-COLUMN_W} z`).join(' '), fill: accent, fillOpacity: 0.05 },
			lines: { d: [...every, COLUMNS * COLUMN_W].map(x => `M ${x} 0 v ${height}`).join(' '), stroke: accent, strokeOpacity: 0.35 }
		})
		if (!old) graph.addCell(back)
	}

	/** One more change of the draft, that can be undone */
	private change (next: TopologyLayout) {
		if (same(next, this.draft)) return this.place(this.draft)
		this.past = [...this.past, this.draft]
		this.future = []
		this.draft = next
		this.place(next)
	}

	private step (back: boolean) {
		const from = back ? this.past : this.future
		if (!from.length) return
		const to = from[from.length - 1]
		if (back) { this.past = from.slice(0, -1); this.future = [...this.future, this.draft] } else { this.future = from.slice(0, -1); this.past = [...this.past, this.draft] }
		this.draft = to
		this.place(to)
	}

	/** The draft with another grid: the services of `loose` go back to their automatic place, and the links of what moves lose
	 * their bends (they were for where it was) */
	private withGrid (grid: Grid, loose?: string): TopologyLayout {
		const { direction: _direction, grid: old, nodes, links, ...rest } = this.draft
		const lanes = this.arranged?.lanes ?? []
		// the places of a layout without a grid are of the whole drawing
		const kept = old ? Object.entries(nodes ?? {}).filter(([id]) => !lanes.find(l => l.id === loose)?.members.includes(id)) : []
		const next: TopologyLayout = { ...rest, grid, ...(kept.length ? { nodes: Object.fromEntries(kept) } : {}) }
		const before = this.arranged?.positions ?? {}
		const after = arrange(this.topology!, next).positions
		const bent = Object.entries(links ?? {}).filter(([key]) => key.split('>').every(id => same(before[id], after[id])))
		return bent.length ? { ...next, links: Object.fromEntries(bent) } : next
	}

	/** The grid drawn; for a layout that has none, the automatic one */
	private grid (): { grid: Grid, counts: Record<string, number> } {
		const lanes = this.arranged?.lanes ?? []
		const counts = countsOf(lanes)
		return { grid: this.arranged?.grid ?? uniform(lanes.map(l => l.id), counts, 'vertical'), counts }
	}

	/** Gives a group another place, size or direction; the others make room */
	private setGroup (id: string, cell: Partial<GroupCell>) {
		const { grid, counts } = this.grid()
		const next = { ...grid[id], ...cell }
		this.change(this.withGrid(settle({ ...grid, [id]: next }, counts, id), cell.direction && cell.direction !== grid[id].direction ? id : undefined))
	}

	private turn (id: string) {
		this.setGroup(id, { direction: this.grid().grid[id].direction === 'vertical' ? 'horizontal' : 'vertical', h: undefined })
	}

	/** Every group the same way: side by side with their services one under another, or the other way round */
	private all (direction: GroupCell['direction']) {
		const { grid, counts } = this.grid()
		this.change({ ...this.withGrid(uniform((this.arranged?.lanes ?? []).map(l => l.id).filter(id => id in grid), counts, direction)), nodes: undefined, links: undefined })
	}

	/** A group taken by the pointer: turned (its icon), sized (its corner) or moved, seen as it goes by the grid */
	private grab (id: string, evt: dia.Event) {
		const paper = this.paper
		const target = evt.target as Element | undefined
		if (!paper) return
		if (target?.closest('[joint-selector="turn"]')) return this.turn(id)
		const sizing = !!target?.closest('[joint-selector="size"]')
		const { grid, counts } = this.grid()
		const cell = grid[id]
		const rows = shapeOf(cell, counts[id]).h
		const from = paper.clientToLocalPoint(evt.clientX ?? 0, evt.clientY ?? 0)
		const start = this.draft
		let next = start
		let last = '0,0'
		const move = (e: PointerEvent) => {
			const at = paper.clientToLocalPoint(e.clientX, e.clientY)
			const dx = Math.round((at.x - from.x) / COLUMN_W)
			const dy = Math.round((at.y - from.y) / ROW_H)
			if (`${dx},${dy}` === last) return
			last = `${dx},${dy}`
			const to: GroupCell = sizing
				? { ...cell, w: Math.min(COLUMNS - cell.x, Math.max(MIN_W, cell.w + dx)), ...(dy ? { h: Math.max(MIN_H, rows + dy) } : {}) }
				: { ...cell, x: Math.min(COLUMNS - cell.w, Math.max(0, cell.x + dx)), y: Math.max(0, cell.y + dy) }
			// a height that is the one it has by itself isn't kept: it goes on growing with its services
			if (to.h && to.h === shapeOf({ ...to, h: undefined }, counts[id]).h) delete to.h
			this.place(start)
			next = dx || dy ? this.withGrid(settle({ ...grid, [id]: to }, counts, id)) : start
			this.place(next)
		}
		const up = () => {
			window.removeEventListener('pointermove', move)
			window.removeEventListener('pointerup', up)
			window.removeEventListener('pointercancel', up)
			this.place(start)
			this.change(next)
			if (!this.userMoved) this.fit()
		}
		window.addEventListener('pointermove', move)
		window.addEventListener('pointerup', up)
		window.addEventListener('pointercancel', up)
	}

	/** What JointJS moved or bent by itself (a service, a link) into the draft */
	private keep () {
		const graph = this.graph
		const arranged = this.arranged
		if (!graph || !arranged || !this.editing) return
		const next: TopologyLayout = { ...this.draft }
		const places = new Map<string, [number, number]>()
		for (const e of graph.getElements()) if (isNode(e.id)) { const { x, y } = e.position(); places.set(String(e.id), [Math.round(x), Math.round(y)]) }
		const moved = [...places].filter(([id, p]) => !same(p, arranged.positions[id].map(Math.round)))
		if (moved.length && arranged.grid) {
			const boxes = new Map(arranged.lanes.flatMap(l => l.members.map(m => [m, l] as const)))
			next.grid = arranged.grid
			next.nodes = { ...next.nodes, ...Object.fromEntries(moved.map(([id, [x, y]]) => [id, inside(x, y, boxes.get(id)!)])) }
			delete next.direction
		} else if (moved.length) next.nodes = Object.fromEntries(places)
		// the bends that a link takes by itself aren't of the person
		const links = Object.fromEntries(graph.getLinks()
			.map(l => [String(l.id), { vertices: (l.vertices() as { x: number, y: number }[]).map(v => [Math.round(v.x), Math.round(v.y)] as [number, number]) }] as const)
			.filter(([key, { vertices }]) => vertices.length && !same(vertices, arranged.routes[key])))
		if (!same(links, this.draft.links ?? {})) next.links = Object.keys(links).length ? links : undefined
		if (!same(next, this.draft)) this.change(next)
		else if (moved.length) this.place(this.draft)
	}

	private get dirty () { return !same(this.draft, this.saved ?? {}) }

	private edit () {
		this.select(undefined)
		this.editing = true
		this.notice = undefined
		this.tint()
		this.paint()
		if (!this.userMoved) this.fit()
	}

	/** Saves the draft; the automatic one (nothing in it) is not having a layout */
	private async save () {
		if (!this.dirty) return
		try {
			const layout = JSON.parse(JSON.stringify(this.draft)) as TopologyLayout
			if (Object.keys(layout).length) await this.client().saveLayout(this.view, layout)
			else await this.client().deleteLayout(this.view)
			this.saved = Object.keys(layout).length ? layout : undefined
			this.notice = this.saved ? t(this.lang, 'saved') : undefined
			this.error = undefined
			this.leave()
		} catch (e) { this.fail(e) }
	}

	/** Out of the edition, with what is saved */
	private leave () {
		this.editing = false
		this.draft = this.saved ?? {}
		this.past = []
		this.future = []
		this.place(this.draft)
		this.paint()
		if (!this.userMoved) this.fit()
	}

	private onKey = (e: KeyboardEvent) => {
		if (!this.editing || !(e.ctrlKey || e.metaKey) || e.altKey) return
		const key = e.key.toLowerCase()
		// in a field, undo is the one of its text
		const field = e.composedPath()[0] instanceof HTMLInputElement
		if (key === 's') this.save()
		else if (field) return
		else if (key === 'z') this.step(!e.shiftKey)
		else if (key === 'y') this.step(false)
		else return
		e.preventDefault()
	}

	/** Whether there is something edited that would be lost */
	get unsaved () { return this.editing && this.dirty }

	private tools (): Tools {
		const { editing } = this
		const zoom = `${Math.round(this.zoom * 100)}%`
		return {
			...(this.canEdit ? {
				edit: { run: () => this.edit(), disabled: editing || !this.topology, pressed: editing },
				save: { run: () => this.save(), disabled: !editing || !this.dirty },
				cancel: { run: () => this.leave(), disabled: !editing },
				automatic: { run: () => this.change({}), disabled: !editing || !Object.keys(this.draft).length },
				undo: { run: () => this.step(true), disabled: !editing || !this.past.length },
				redo: { run: () => this.step(false), disabled: !editing || !this.future.length }
			} : {}),
			zoomOut: { run: () => this.zoomBy(1 / 1.2), text: zoom },
			zoomIn: { run: () => this.zoomBy(1.2) },
			fit: { run: () => { this.userMoved = false; this.fit() } },
			png: { run: () => { this.png() }, disabled: editing },
			refresh: { run: () => { this.load() }, disabled: editing }
		}
	}

	/** The whole graph (not only what's in view) as a PNG */
	private async png () {
		const paper = this.paper
		if (!paper) return
		const pad = 24
		const area = paper.getContentArea()
		const w = Math.ceil(area.width + pad * 2)
		const h = Math.ceil(area.height + pad * 2)
		const svg = paper.svg.cloneNode(true) as SVGSVGElement
		svg.querySelector('.joint-layers')?.removeAttribute('transform')
		svg.querySelectorAll('.joint-tools').forEach(n => n.remove())
		svg.setAttribute('xmlns', 'http://www.w3.org/2000/svg')
		svg.setAttribute('width', String(w))
		svg.setAttribute('height', String(h))
		svg.setAttribute('viewBox', `${area.x - pad} ${area.y - pad} ${w} ${h}`)
		svg.removeAttribute('style')
		// a data: URL, that a page with a strict img-src (the oversight IDE) lets through, not a blob:
		const url = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(svg))}`
		try {
			const img = new Image()
			await new Promise<void>((resolve, reject) => { img.onload = () => resolve(); img.onerror = () => reject(new Error('the graph could not be drawn')); img.src = url })
			const canvas = document.createElement('canvas')
			canvas.width = w * 2
			canvas.height = h * 2
			const ctx = canvas.getContext('2d')!
			ctx.fillStyle = this.color('--ov-bg', '#ffffff')
			ctx.fillRect(0, 0, canvas.width, canvas.height)
			ctx.scale(2, 2)
			ctx.drawImage(img, 0, 0)
			const a = document.createElement('a')
			a.href = canvas.toDataURL('image/png')
			a.download = `${this.topology?.site ?? 'oversight'}-${this.view.replace('/', '-')}.png`
			a.click()
		} catch (e) { this.fail(e) }
	}

	/** The groups one by one, for who would rather write it than drag it */
	private form () {
		const L = this.lang
		const { grid, counts } = this.grid()
		const number = (id: string, key: 'x' | 'y' | 'w' | 'h', label: string, value: number | undefined, min: number, max: number | undefined, plus = 0) => html`<label>${label}
			<input type="number" min=${min} max=${max ?? nothing} placeholder=${key === 'h' ? t(L, 'auto') : nothing} .value=${value === undefined ? '' : String(value)}
				@change=${(e: Event) => {
					const field = e.target as HTMLInputElement
					const written = field.value.trim() === '' ? undefined : Number(field.value)
					if (written !== undefined || key === 'h') this.setGroup(id, { [key]: written === undefined ? undefined : written - plus })
					// what isn't possible is put within the grid: the field says what it was left as
					const cell = this.grid().grid[id][key]
					field.value = cell === undefined ? '' : String(cell + plus)
				}}></label>`
		const way = (direction: GroupCell['direction'], on: boolean | undefined, run: () => void, label: TextKey) => html`<button type="button" aria-pressed=${on === undefined ? nothing : String(on)} @click=${run}>${icon(direction, 14)}${t(L, label)}</button>`
		return html`<div class="groups">
			<div class="hint" style="margin-bottom:8px">${t(L, 'arrangeHint')}</div>
			<div class="pair" style="margin-bottom:10px">${way('vertical', undefined, () => this.all('vertical'), 'allVertical')}${way('horizontal', undefined, () => this.all('horizontal'), 'allHorizontal')}</div>
			${(this.arranged?.lanes ?? []).map(l => l.id).sort((a, b) => grid[a].y - grid[b].y || grid[a].x - grid[b].x).map(id => {
				const cell = grid[id]
				const turn = (direction: GroupCell['direction']) => () => { if (cell.direction !== direction) this.turn(id) }
				return html`<fieldset><legend>${this.laneName(id)} <span class="hint">${counts[id]}</span></legend>
					<div class="pair">${way('vertical', cell.direction === 'vertical', turn('vertical'), 'vertical')}${way('horizontal', cell.direction === 'horizontal', turn('horizontal'), 'horizontal')}</div>
					<div class="numbers">
						${number(id, 'x', t(L, 'column'), cell.x + 1, 1, COLUMNS - MIN_W + 1, 1)}${number(id, 'w', t(L, 'width'), cell.w, MIN_W, COLUMNS)}
						${number(id, 'y', t(L, 'row'), cell.y + 1, 1, undefined, 1)}${number(id, 'h', t(L, 'height'), cell.h, MIN_H, undefined)}
					</div></fieldset>`
			})}</div>`
	}

	override render () {
		const L = this.lang
		return html`
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${this.barless ? nothing : html`<ov-toolbar only .lang=${L} .tools=${this.tools()} style="margin-bottom:8px;border:1px solid var(--ov-border, #d9dee4);border-radius:8px"></ov-toolbar>`}
			<div class="stage ${this.editing ? 'editing' : ''}">
				<div class="canvas"></div>
				${this.editing ? this.form() : nothing}
			</div>
			<div class="legend">${(['running', 'starting', 'degraded', 'blocked', 'stopped', 'missing'] as State[]).map(s => html`<span><i style="background:${COLORS[s]}"></i>${t(L, s)}</span>`)}
				<span>— ${t(L, 'required')}</span><span>- - ${t(L, 'optionalLink')}</span>
				<span style="margin-left:auto">${this.editing ? nothing : this.notice ?? (this.saved ? t(L, 'savedLayout') : t(L, 'autoLayout'))}</span></div>`
	}
}

if (!customElements.get('ov-topology')) customElements.define('ov-topology', OvTopology)

declare global {
	interface HTMLElementTagNameMap { 'ov-topology': OvTopology }
}
