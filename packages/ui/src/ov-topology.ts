// <ov-topology>: the services as a graph (docs/OVERSIGHT.md §12), drawn with JointJS (MPL-2.0) from what the scenario
// says — one lane per layer in its order, a node per service (its state's LED, its class), a link per relation coloured by
// the state of what it needs — and arranged automatically (topology-layout.ts) unless the view has a layout in oversight's
// layout.yaml (`/v1/layouts/{view}`), which wins node by node. With the `layout` permission the person can arrange it:
// drag nodes (their lane follows), bend links (drag a link; double-click a bend to remove it), turn the lanes (right ↔
// down) and save, or go back to the automatic arrangement. Wheel zooms around the pointer, dragging the background pans;
// a PNG of the whole graph. Properties: api, getToken, lang, pollInterval (ms; the states), view (default `layers`),
// selected. Events: ov-select (detail: the ServiceStatus, or undefined), ov-error.
import { LitElement, css, html, nothing } from 'lit'
import { dia, linkTools, shapes } from '@joint/core'
import { createClient, type OversightError, type TokenSource } from './client.ts'
import { COLORS } from './colors.ts'
import { textOf } from './text.ts'
import { t } from './texts.ts'
import { arrange, fit, linkKey, NODE_H, NODE_W } from './topology-layout.ts'
import type { ServiceStatus, State, Topology, TopologyLayout } from './types.ts'

const MIN_SCALE = 0.15
const MAX_SCALE = 2.5
const LANE_PREFIX = 'lane:'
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
		label: { x: 14, y: 18, fontSize: 12, fontWeight: 700, fontFamily: FONT, textVerticalAnchor: 'middle', textAnchor: 'start', letterSpacing: 0.6 }
	}
}, { markup: [{ tagName: 'rect', selector: 'body' }, { tagName: 'text', selector: 'label' }] })

const cellNamespace = { ...shapes, oversight: { Node: OvNode, Lane: OvLane } }

export class OvTopology extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		view: { type: String },
		selected: { type: String },
		getToken: { attribute: false },
		editing: { state: true },
		dirty: { state: true },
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
	editing = false
	dirty = false
	canEdit = false
	error?: string
	notice?: string

	private topology?: Topology
	private saved?: TopologyLayout
	private direction: 'right' | 'down' = 'right'
	private services = new Map<string, ServiceStatus>()
	private graph?: dia.Graph
	private paper?: dia.Paper
	private programmatic = false
	private userMoved = false
	private timer?: ReturnType<typeof setTimeout>
	private cleanup: (() => void)[] = []

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.bar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-bottom: 8px; }
		.bar .grow { flex: 1; }
		button { font: inherit; font-size: 13px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 3px 10px; cursor: pointer; }
		button.primary { background: var(--ov-accent, #2f6fde); border-color: var(--ov-accent, #2f6fde); color: #fff; }
		button:disabled { opacity: .5; cursor: default; }
		.hint { font-size: 12px; color: var(--ov-muted, #6b7785); }
		.canvas { position: relative; height: var(--ov-topology-height, 70vh); min-height: 380px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; overflow: hidden; cursor: grab; background: var(--ov-bg, #fff); }
		.canvas > div { width: 100%; height: 100%; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		.legend { display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 12px; color: var(--ov-muted, #6b7785); margin-top: 6px; }
		.legend i { display: inline-block; width: 9px; height: 9px; border-radius: 50%; margin-right: 4px; vertical-align: -1px; }
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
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
				client.topology(), client.layout(this.view).catch(() => null), client.whoami().catch(() => ({ permissions: [] as string[] }))
			])
			this.topology = topology
			this.saved = saved ?? undefined
			this.direction = saved?.direction === 'down' ? 'down' : 'right'
			this.canEdit = who.permissions.includes('layout')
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
			const status = await this.client().status()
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

	private teardown () {
		for (const c of this.cleanup) c()
		this.cleanup = []
		this.paper?.remove()
		this.paper = undefined
		this.graph = undefined
	}

	/** Draws the graph: the lanes, the nodes where the layout or the arrangement puts them, the links with their bends */
	private build (layout: TopologyLayout | undefined = this.saved) {
		const topology = this.topology
		const host = this.renderRoot.querySelector('.canvas') as HTMLElement | null
		if (!topology || !host) return
		this.teardown()
		const el = document.createElement('div')
		host.replaceChildren(el)
		const graph = new dia.Graph({}, { cellNamespace })
		const paper = new dia.Paper({
			el,
			model: graph,
			width: '100%',
			height: '100%',
			async: false,
			interactive: (view: dia.CellView) => this.editing && !String(view.model.id).startsWith(LANE_PREFIX) ? { elementMove: true, linkMove: false, labelMove: false } : false,
			background: { color: 'transparent' },
			cellViewNamespace: cellNamespace,
			defaultConnector: { name: 'rounded', args: { radius: 10 } }
		})
		this.graph = graph
		this.paper = paper
		const effective: TopologyLayout = { ...layout, direction: this.direction }
		const { positions, lanes } = arrange(topology, effective)
		const muted = this.color('--ov-muted', '#6b7785')
		const border = this.color('--ov-border', '#d9dee4')
		const cells: dia.Cell[] = lanes.map(l => new OvLane({
			id: LANE_PREFIX + l.id,
			position: { x: l.x, y: l.y },
			size: { width: l.width, height: l.height },
			attrs: {
				body: { fill: muted, fillOpacity: 0.05, stroke: border },
				label: { text: (l.id ? textOf(topology.layers.find(x => x.id === l.id)?.name, this.lang) || l.id : t(this.lang, 'otherLayer')).toUpperCase(), fill: muted }
			}
		}))
		const drawn = new Set(Object.keys(positions))
		for (const n of topology.nodes) {
			if (!drawn.has(n.id)) continue
			const [x, y] = positions[n.id]
			cells.push(new OvNode({ id: n.id, position: { x, y }, attrs: { label: { text: n.name } } }))
		}
		const seen = new Set<string>()
		for (const r of topology.relations) {
			const key = linkKey(r.from, r.to)
			if (r.from === r.to || seen.has(key) || !drawn.has(r.from) || !drawn.has(r.to)) continue
			seen.add(key)
			const vertices = layout?.links?.[key]?.vertices ?? []
			cells.push(new shapes.standard.Link({
				id: key,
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
			for (const e of graph.getElements()) if (!String(e.id).startsWith(LANE_PREFIX)) { const p = e.position(); at[String(e.id)] = [p.x, p.y] }
			for (const l of lanes) {
				const box = fit(l.members, at, this.direction === 'down')
				graph.getCell(LANE_PREFIX + l.id)?.set({ position: { x: box.x, y: box.y }, size: { width: box.width, height: box.height } })
			}
		}
		graph.on('change:position', (cell: dia.Cell) => {
			if (this.programmatic || String(cell.id).startsWith(LANE_PREFIX)) return
			this.programmatic = true
			lanesFit()
			this.programmatic = false
			this.dirty = true
		})
		graph.on('change:vertices', () => { if (!this.programmatic) this.dirty = true })
		paper.on('link:mouseenter', (view: dia.LinkView) => {
			if (!this.editing || view.hasTools()) return
			view.addTools(new dia.ToolsView({ tools: [new linkTools.Vertices({ vertexAdding: true, redundancyRemoval: true, snapRadius: 10 })] }))
		})
		paper.on('link:mouseleave', (view: dia.LinkView) => view.removeTools())
		paper.on('element:pointerclick', (view: dia.ElementView) => {
			const id = String(view.model.id)
			if (id.startsWith(LANE_PREFIX)) return this.select(undefined)
			this.select(id)
		})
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
		const onUp = () => { if (drag && !drag.moved) this.select(undefined); drag = undefined }
		window.addEventListener('pointermove', onMove)
		window.addEventListener('pointerup', onUp)
		const ro = new ResizeObserver(() => { if (!this.userMoved) this.fit() })
		ro.observe(host)
		this.cleanup.push(() => { window.removeEventListener('pointermove', onMove); window.removeEventListener('pointerup', onUp); ro.disconnect() })
		this.dirty = false
		this.userMoved = false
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
				body: { fill: selected ? `color-mix(in srgb, ${accent} 12%, ${surface})` : surface, stroke: selected ? accent : bad ? this.stateColor(state) : border, strokeWidth: selected ? 2.4 : 1.4, opacity: n.supervised ? 1 : 0.6 },
				label: { fill: fg },
				sub: { fill: bad ? this.stateColor(state) : muted, text: state ? t(this.lang, state) : (n.kind !== 'service' ? n.kind : '') },
				led: { fill: this.stateColor(state), stroke: surface },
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

	/** What is drawn now as a layout: every node's place, every bent link, the direction; the rest as saved */
	private current (): TopologyLayout {
		const out: TopologyLayout = { direction: this.direction, nodes: {}, links: {} }
		if (this.saved?.layers) out.layers = this.saved.layers
		if (this.saved?.hidden) out.hidden = this.saved.hidden
		for (const e of this.graph?.getElements() ?? []) {
			if (String(e.id).startsWith(LANE_PREFIX)) continue
			const { x, y } = e.position()
			out.nodes![String(e.id)] = [Math.round(x), Math.round(y)]
		}
		for (const l of this.graph?.getLinks() ?? []) {
			const vs = l.vertices() as { x: number, y: number }[]
			if (vs.length) out.links![String(l.id)] = { vertices: vs.map(v => [Math.round(v.x), Math.round(v.y)]) }
		}
		return out
	}

	private async save () {
		try {
			const layout = this.current()
			await this.client().saveLayout(this.view, layout)
			this.saved = layout
			this.dirty = false
			this.editing = false
			this.notice = t(this.lang, 'saved')
			this.paint()
		} catch (e) { this.fail(e) }
	}

	private cancel () {
		this.editing = false
		this.direction = this.saved?.direction === 'down' ? 'down' : 'right'
		this.build()
	}

	/** Back to the automatic arrangement: forgets the view's layout */
	private async automatic () {
		try {
			await this.client().deleteLayout(this.view)
			this.saved = undefined
			this.direction = 'right'
			this.editing = false
			this.notice = undefined
			this.build()
		} catch (e) { this.fail(e) }
	}

	/** Lanes right ↔ down: laid out again (the places saved were for the other direction) */
	private turn () {
		this.direction = this.direction === 'right' ? 'down' : 'right'
		this.build({ ...this.saved, direction: this.direction, nodes: {}, links: {} })
		this.dirty = true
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
		const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(svg)], { type: 'image/svg+xml' }))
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
			a.download = `${this.topology?.site ?? 'oversight'}-${this.view}.png`
			a.click()
		} catch (e) { this.fail(e) } finally { URL.revokeObjectURL(url) }
	}

	override render () {
		const L = this.lang
		return html`
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			<div class="bar">
				<button title=${t(L, 'zoomIn')} @click=${() => this.zoomBy(1.2)}>＋</button>
				<button title=${t(L, 'zoomOut')} @click=${() => this.zoomBy(1 / 1.2)}>－</button>
				<button title=${t(L, 'fit')} @click=${() => { this.userMoved = false; this.fit() }}>⤢</button>
				<button title=${t(L, 'png')} @click=${() => this.png()}>PNG</button>
				<span class="grow"></span>
				${this.editing
					? html`<span class="hint">${t(L, 'arrangeHint')}</span>
						<button @click=${() => this.turn()}>${this.direction === 'right' ? t(L, 'lanesDown') : t(L, 'lanesRight')}</button>
						<button @click=${() => this.automatic()}>${t(L, 'automatic')}</button>
						<button @click=${() => this.cancel()}>${t(L, 'cancel')}</button>
						<button class="primary" ?disabled=${!this.dirty} @click=${() => this.save()}>${t(L, 'save')}</button>`
					: html`${this.notice ? html`<span class="hint">${this.notice}</span>` : nothing}
						<span class="hint">${this.saved ? t(L, 'savedLayout') : t(L, 'autoLayout')}</span>
						${this.canEdit ? html`<button @click=${() => { this.editing = true; this.notice = undefined; this.paint() }}>${t(L, 'arrange')}</button>` : nothing}`}
			</div>
			<div class="canvas"></div>
			<div class="legend">${(['running', 'starting', 'degraded', 'blocked', 'stopped', 'missing'] as State[]).map(s => html`<span><i style="background:${COLORS[s]}"></i>${t(L, s)}</span>`)}
				<span>— ${t(L, 'required')}</span><span>- - ${t(L, 'optionalLink')}</span></div>`
	}
}

if (!customElements.get('ov-topology')) customElements.define('ov-topology', OvTopology)

declare global {
	interface HTMLElementTagNameMap { 'ov-topology': OvTopology }
}
