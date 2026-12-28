// <ov-node>: one service of an oversight (docs/OVERSIGHT.md §12), as a side panel: it reads well from 300 px and takes what
// it is given. Always in sight, its name, its state and the controls this caller may use (start / restart / stop, each
// confirmed; what it can't do says why); under them, tabs: Summary (its health, what it uses now with the last samples,
// its instances), Metrics (every preset over a range), Logs (the platform's, or a telemetry backend's), Traces
// (<ov-traces>), Alerts (<ov-alerts>), Relations (what it depends on and what depends on it) and Details (its properties, ports, links and
// attributes). Metrics, traces and the backends' logs need an `oversight ops` in opsApi. Given a height, only what is under
// the tabs scrolls.
// Properties: api, opsApi (attribute ops-api), getToken, lang, serviceId (attribute service-id), pollInterval (ms, the
// service and its stats; 0 = never), look (`view/role`: only what that role sees of it), closable, entries (service → the ways the page can open it; shown in Summary).
// Events: ov-action (detail: { id, action }) after a control succeeds, ov-select (detail: { id }) a related service was
// picked, ov-error (detail: { message, status }), ov-close (the close button, shown with the `closable`
// attribute), ov-open (detail: { id, name }) one of its `entries` was picked.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, createOpsClient, type Action, type OversightError, type TokenSource } from './client.ts'
import { missingDependencies, seesOf, textOf } from './text.ts'
import { presetTitle, t, type TextKey } from './texts.ts'
import './ov-alerts.ts'
import './ov-traces.ts'
import { COLORS } from './colors.ts'
import { CHART_STYLES, seriesColor, sparkline } from './chart.ts'
import { icon } from './icons.ts'
import { allToolLinks, toolLinks } from './tool-links.ts'
import './ov-chart.ts'
import { formatBytes, formatValue, totalOf } from './format.ts'
import type { Aspect, InstanceStats, LogLine, Series, ServiceStatus, State, Status, TelemetryLog, TelemetrySources, ToolLink, Topology, TopologyRelation } from './types.ts'

const ACTIONS: Action[] = ['start', 'restart', 'stop']
type View = 'overview' | 'metrics' | 'logs' | 'traces' | 'alerts' | 'relations' | 'details'
const VIEWS: View[] = ['overview', 'metrics', 'logs', 'traces', 'alerts', 'relations', 'details']
/** What a role has to see of the service for a tab to be there */
const NEEDS: Partial<Record<View, Aspect>> = { metrics: 'metrics', logs: 'logs', traces: 'traces', alerts: 'alerts' }
/** The order of the charts; the rest, by name */
const FIRST = ['containerCpu', 'containerMemory', 'containerNetwork', 'containerDiskIo', 'httpRate', 'httpErrors', 'httpP95']
const rank = (p: string) => { const i = FIRST.indexOf(p); return i < 0 ? FIRST.length : i }
const METRICS_EVERY = 60000
const TAILS = [100, 200, 500, 1000]
/** Seconds: 15 min, 1 h, 6 h, 24 h */
const RANGES = [900, 3600, 21600, 86400]
const PLATFORM = ''
/** How many samples of the stats are kept for the sparklines */
const SAMPLES = 60

const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : `${secs / 3600} h`
const localTime = (iso: string) => {
	const d = new Date(iso)
	if (Number.isNaN(d.getTime())) return iso
	const p = (n: number) => String(n).padStart(2, '0')
	return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`
}
const severityClass = (s?: string | null) => {
	const v = (s ?? '').toLowerCase()
	return /err|fatal|crit|alert|emerg|panic/.test(v) ? 'err' : /warn/.test(v) ? 'warn' : ''
}

export class OvNode extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		serviceId: { type: String, attribute: 'service-id' },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		look: { type: String },
		closable: { type: Boolean },
		getToken: { attribute: false },
		entries: { attribute: false },
		service: { state: true },
		error: { state: true },
		pending: { state: true },
		busy: { state: true },
		notice: { state: true },
		logs: { state: true },
		logsError: { state: true },
		tail: { state: true },
		follow: { state: true },
		opsApi: { type: String, attribute: 'ops-api' },
		sources: { state: true },
		links: { state: true },
		logSource: { state: true },
		since: { state: true },
		filterText: { state: true },
		tlogs: { state: true },
		stats: { state: true },
		statsError: { state: true },
		presets: { state: true },
		range: { state: true },
		charts: { state: true },
		metricError: { state: true },
		around: { state: true },
		aroundError: { state: true },
		copied: { state: true },
		view: { state: true }
	}

	api = ''
	lang = 'en'
	serviceId = ''
	pollInterval = 5000
	/** The view, or the view as one of its roles, it is looked at from */
	look?: string
	closable = false
	getToken?: TokenSource
	/** The ways the page that has it can open the service */
	entries?: (service: ServiceStatus) => { name: string, protocol: string, url: string }[]
	service?: ServiceStatus
	error?: string
	/** The action waiting for its confirmation */
	pending?: Action
	busy = false
	notice?: string
	logs?: LogLine[]
	logsError?: string
	tail = 200
	follow = false
	opsApi = ''
	sources?: TelemetrySources
	/** Where the tools show the service, by range */
	links: Record<number, ToolLink[]> = {}
	/** The logs' source: PLATFORM or a telemetry source's name */
	logSource?: string
	since = 3600
	filterText = ''
	tlogs?: TelemetryLog[]
	stats?: InstanceStats[]
	statsError?: string
	presets?: string[]
	range = 3600
	/** Each preset's series, or why there are none */
	charts: Record<string, Series[] | string> = {}
	metricError?: string
	/** The graph and the states around it, for its relations */
	around?: { topology: Topology, status: Status }
	aroundError?: string
	copied?: string
	view: View = 'overview'
	private history: { cpu: number[], memory: number[] } = { cpu: [], memory: [] }
	private timer?: ReturnType<typeof setTimeout>
	private logTimer?: ReturnType<typeof setTimeout>
	private metricTimer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: flex; flex-direction: column; min-width: 0; min-height: 0; container-type: inline-size; font: 13px/1.45 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		* { box-sizing: border-box; }
		header { flex: none; padding: 12px 14px 10px; }
		.line { display: flex; align-items: center; gap: 8px; }
		h2 { margin: 0; min-width: 0; font-size: 16px; font-weight: 650; letter-spacing: -.01em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
		.pill { display: inline-flex; flex: none; align-items: center; gap: 5px; padding: 1px 8px; border-radius: 999px; font-size: 11.5px; font-weight: 600; white-space: nowrap; }
		.tools { display: inline-flex; flex: none; gap: 2px; margin-left: auto; }
		.sub { margin-top: 3px; color: var(--ov-muted, #6b7785); font-size: 12.5px; overflow-wrap: anywhere; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex: none; }
		button, select { font: inherit; font-size: 12.5px; color: inherit; background: var(--ov-bg, transparent); border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 4px 9px; cursor: pointer; }
		select { min-width: 0; padding: 4px 5px; text-overflow: ellipsis; }
		button:hover:not(:disabled) { border-color: var(--ov-accent, #2f6fde); }
		button:focus-visible, select:focus-visible, input:focus-visible, .body:focus-visible { outline: 2px solid var(--ov-accent, #2f6fde); outline-offset: -1px; }
		button.tool { display: inline-flex; align-items: center; justify-content: center; width: 28px; height: 28px; padding: 0; border-color: transparent; background: none; }
		button.tool:hover:not(:disabled) { border-color: var(--ov-border, #d9dee4); background: color-mix(in srgb, var(--ov-fg, #1f2933) 5%, transparent); }
		button.tool:disabled { opacity: .35; cursor: default; }
		button.tool.danger:not(:disabled) { color: var(--ov-blocked, #d64545); }
		button.primary { background: var(--ov-accent, #2f6fde); border-color: var(--ov-accent, #2f6fde); color: var(--ov-on-accent, #fff); }
		button.stop { background: var(--ov-blocked, #d64545); border-color: var(--ov-blocked, #d64545); color: #fff; }
		.sep { width: 1px; margin: 5px 3px; background: var(--ov-border, #d9dee4); }
		.confirm { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; margin-top: 10px; padding: 8px 10px; border-radius: 6px; background: color-mix(in srgb, var(--ov-degraded, #d99a1e) 12%, transparent); }
		.confirm span { flex: 1; }
		nav { display: flex; flex: none; padding: 0 6px; border-bottom: 1px solid var(--ov-border, #d9dee4); overflow-x: auto; scrollbar-width: none; }
		nav button { flex: none; padding: 7px 8px; border: none; border-bottom: 2px solid transparent; border-radius: 0; color: var(--ov-muted, #6b7785); background: none; }
		nav button:hover { color: var(--ov-fg, #1f2933); }
		nav button[aria-selected=true] { color: var(--ov-fg, #1f2933); border-bottom-color: var(--ov-accent, #2f6fde); font-weight: 600; }
		.body { flex: 1 1 auto; min-height: 0; overflow: auto; padding: 12px 14px 16px; }
		section + section { margin-top: 16px; padding-top: 14px; border-top: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 70%, transparent); }
		h3 { display: flex; align-items: baseline; gap: 6px; margin: 0 0 8px; font-size: 12.5px; font-weight: 600; }
		h3 .muted { font-weight: 400; }
		.muted { color: var(--ov-muted, #6b7785); }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		dl { display: grid; grid-template-columns: minmax(88px, max-content) minmax(0, 1fr); gap: 6px 14px; margin: 0; }
		dt { color: var(--ov-muted, #6b7785); }
		dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
		.uses { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0 28px; }
		.use { display: grid; grid-template-columns: 78px minmax(0, 1fr) auto; align-items: center; gap: 2px 12px; min-height: 36px; padding: 5px 0; border-bottom: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 50%, transparent); }
		.use:last-child { border-bottom: none; }
		.use b { font-size: 14px; font-weight: 600; text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
		.use .pairs { grid-column: 2 / -1; text-align: right; font-variant-numeric: tabular-nums; }
		.use .pairs span + span { margin-left: 12px; }
		.use .spark { width: 100%; height: 22px; }
		.use small { grid-column: 2 / -1; font-size: 11.5px; text-align: right; color: var(--ov-muted, #6b7785); }
		.item { display: block; width: 100%; padding: 8px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; text-align: left; background: none; }
		.item + .item { margin-top: 6px; }
		.item .line { min-width: 0; }
		.item .mono { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
		.item .end { margin-left: auto; flex: none; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.item .facts { display: flex; flex-wrap: wrap; gap: 2px 12px; margin: 4px 0 0 16px; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.item .facts b { font-weight: 500; color: var(--ov-fg, #1f2933); }
		.tag { padding: 0 6px; border-radius: 4px; font-size: 11.5px; color: var(--ov-muted, #6b7785); background: color-mix(in srgb, var(--ov-fg, #1f2933) 6%, transparent); white-space: nowrap; }
		.chips { display: flex; flex-wrap: wrap; gap: 4px; }
		.tags { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
		a { display: inline-flex; align-items: center; gap: 4px; color: var(--ov-accent, #2f6fde); }
		.copy { display: inline-flex; align-items: center; padding: 1px; border-color: transparent; background: none; vertical-align: -3px; color: var(--ov-muted, #6b7785); }
		.error, .notice { padding: 7px 10px; border-radius: 6px; margin: 0 0 10px; overflow-wrap: anywhere; }
		header > .error, header > .notice { margin: 10px 0 0; }
		.error { color: var(--ov-blocked, #d64545); background: color-mix(in srgb, var(--ov-blocked, #d64545) 9%, transparent); }
		.notice { background: color-mix(in srgb, var(--ov-running, #2e9b5e) 12%, transparent); }
		.filters { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-bottom: 12px; }
		.filters input[type=search] { flex: 1 1 120px; min-width: 0; padding: 4px 8px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; font-size: 12.5px; }
		.filters label { display: inline-flex; align-items: center; gap: 5px; }
		.filters .tool { margin-left: auto; }
		dd.chips { gap: 4px 14px; }
		.charts { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 340px), 1fr)); gap: 18px 24px; --ov-chart-height: 120px; }
		.logs { margin: 0 -14px; font: 11.5px/1.5 ui-monospace, monospace; }
		.log { display: grid; grid-template-columns: 58px minmax(0, 1fr); gap: 0 8px; padding: 2px 14px 2px 11px; border-left: 3px solid transparent; }
		.log:hover { background: color-mix(in srgb, var(--ov-fg, #1f2933) 4%, transparent); }
		.log time { color: var(--ov-muted, #6b7785); }
		.log span { white-space: pre-wrap; overflow-wrap: anywhere; }
		.log.err { border-left-color: var(--ov-blocked, #d64545); background: color-mix(in srgb, var(--ov-blocked, #d64545) 6%, transparent); }
		.log.warn { border-left-color: var(--ov-degraded, #d99a1e); }
		@container (min-width: 620px) { .uses { grid-template-columns: repeat(2, minmax(0, 1fr)); } .log { grid-template-columns: 136px minmax(0, 1fr); } }
		${unsafeCSS(CHART_STYLES)}
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		clearTimeout(this.logTimer)
		clearTimeout(this.metricTimer)
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if ((changed.has('serviceId') && changed.get('serviceId') !== undefined) || (changed.has('api') && changed.get('api') !== undefined) || (changed.has('look') && this.service)) {
			this.service = undefined
			this.logs = undefined
			this.tlogs = undefined
			this.stats = undefined
			this.presets = undefined
			this.links = {}
			this.charts = {}
			this.logsError = undefined
			this.metricError = undefined
			this.history = { cpu: [], memory: [] }
			this.pending = undefined
			this.notice = undefined
			this.load()
		}
	}

	private client () { return createClient(this.api, this.getToken) }
	private ops () { return createOpsClient(this.opsApi, this.getToken) }

	/** Reads the service and its logs now, then the service every pollInterval */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api || !this.serviceId) return
		this.abort = new AbortController()
		try {
			this.service = await this.client().service(this.serviceId, this.abort.signal, this.look)
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.opsApi && this.sources === undefined) {
			try {
				this.sources = await this.ops().sources(this.abort.signal)
			} catch (e) {
				if ((e as Error).name === 'AbortError') return
				this.sources = { logs: [], metrics: {} }
			}
		}
		this.loadLinks(this.range)
		if (this.logSource === undefined) this.logSource = this.sources?.defaultLogs ?? PLATFORM
		if (this.service?.supervised && this.sees('resources')) this.loadStats()
		if (this.service) {
			// the tab that was open may be of what isn't seen of this one
			if (!this.views().includes(this.view)) this.view = 'overview'
			this.enter()
		}
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	private sees (aspect: Aspect) { return !!this.service && seesOf(this.service, aspect) }

	/** The tabs there are: the ones of what is seen of it, that some source tells */
	private views (): View[] {
		const told: Partial<Record<View, boolean>> = { traces: !!this.sources?.traces?.length, alerts: !!this.sources?.alerts?.length, metrics: !!this.opsApi }
		return VIEWS.filter(v => (told[v] ?? true) && (!NEEDS[v] || this.sees(NEEDS[v])))
	}

	/** Once by range: they don't change. An older oversight-ops has none */
	private async loadLinks (range: number) {
		if (!this.opsApi || !this.service || this.links[range]) return
		const id = this.serviceId
		const links = await this.ops().links(id, range).catch(() => [])
		if (id === this.serviceId) this.links = { ...this.links, [range]: links }
	}

	private async loadStats () {
		const id = this.serviceId
		try {
			const stats = await this.client().stats(id, this.abort?.signal)
			if (id !== this.serviceId) return
			this.stats = stats
			this.statsError = undefined
			const total = totalOf(stats)
			const keep = (list: number[], v?: number | null) => v == null ? list : [...list, v].slice(-SAMPLES)
			this.history = { cpu: keep(this.history.cpu, total.cpuPercent), memory: keep(this.history.memory, total.memoryBytes) }
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.stats = []
			this.statsError = (e as Error).message
		}
	}

	/** What the open tab needs and isn't there yet: the others aren't asked for */
	private enter () {
		if (this.view === 'metrics' && this.opsApi && this.presets === undefined) this.loadMetrics()
		else if (this.view === 'logs' && this.logs === undefined && this.tlogs === undefined) this.loadLogs()
		else if (this.view === 'relations') this.loadAround()
	}

	private open (view: View) {
		this.view = view
		this.renderRoot.querySelector('.body')?.scrollTo({ top: 0 })
		this.enter()
	}

	/** Every preset over the range, each one drawn as it comes; again every minute while they are in sight */
	async loadMetrics () {
		clearTimeout(this.metricTimer)
		if (!this.opsApi || !this.serviceId) return
		const id = this.serviceId
		const range = this.range
		const ops = this.ops()
		const mine = () => id === this.serviceId && range === this.range
		try {
			const presets = this.presets ?? (await ops.presets(id)).sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
			if (!mine()) return
			this.presets = presets
			this.metricError = undefined
			await Promise.all(presets.map(async preset => {
				let answer: Series[] | string
				try {
					const { series, errors } = await ops.compare([id], preset, range)
					answer = errors[id] ?? series
				} catch (e) { answer = (e as Error).message }
				if (mine()) this.charts = { ...this.charts, [preset]: answer }
			}))
		} catch (e) {
			if (!mine()) return
			this.presets = []
			this.metricError = (e as Error).message
		}
		clearTimeout(this.metricTimer)
		if (this.isConnected && this.pollInterval > 0) this.metricTimer = setTimeout(() => { if (this.view === 'metrics') this.loadMetrics(); else this.presets = undefined }, METRICS_EVERY)
	}

	private async loadAround () {
		try {
			const client = this.client()
			const [topology, status] = await Promise.all([this.around?.topology ?? client.topology(), client.status()])
			this.around = { topology, status }
			this.aroundError = undefined
		} catch (e) { this.aroundError = (e as Error).message }
	}

	async loadLogs () {
		clearTimeout(this.logTimer)
		if (!this.serviceId) return
		const id = this.serviceId
		try {
			if (this.logSource) {
				const lines = await this.ops().logs(id, { since: this.since, limit: this.tail, contains: this.filterText })
				if (id !== this.serviceId) return
				this.tlogs = lines
				this.logs = undefined
			} else {
				const lines = await this.client().logs(id, this.tail)
				if (id !== this.serviceId) return
				this.logs = lines
				this.tlogs = undefined
			}
			this.logsError = undefined
			await this.updateComplete
			const body = this.renderRoot.querySelector('.body')
			if (body && this.view === 'logs') body.scrollTop = body.scrollHeight
		} catch (e) {
			if (this.logSource) this.tlogs = []
			else this.logs = []
			this.logsError = (e as Error).message
		}
		clearTimeout(this.logTimer)
		if (this.follow && this.isConnected) this.logTimer = setTimeout(() => { if (this.view === 'logs') this.loadLogs(); else this.logs = this.tlogs = undefined }, 3000)
	}

	private async run (action: Action) {
		this.pending = undefined
		this.busy = true
		this.notice = undefined
		try {
			await this.client().act(this.serviceId, action)
			this.notice = `${t(this.lang, action)}: ${t(this.lang, 'done')}`
			this.dispatchEvent(new CustomEvent('ov-action', { detail: { id: this.serviceId, action } }))
		} catch (e) {
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		} finally {
			this.busy = false
		}
		await this.load()
		if (this.view === 'logs') this.loadLogs()
	}

	private dot (state: string) {
		const c = COLORS[state as State] ?? COLORS.unknown
		return html`<span class="dot" style="background: var(--ov-${state}, ${c})"></span>`
	}

	/** The controls, as icons: what can't be done says why */
	private controls (s: ServiceStatus) {
		return ACTIONS.map(a => {
			const can = s.capabilities.includes(a)
			const label = t(this.lang, a)
			return html`<button type="button" class="tool ${a === 'stop' ? 'danger' : ''}" aria-label=${label} title=${can || !s.unavailable[a] ? label : `${label}: ${s.unavailable[a]}`}
				?disabled=${!can || this.busy} @click=${() => { this.pending = a }}>${icon(a, 16)}</button>`
		})
	}

	private confirmation (s: ServiceStatus) {
		const a = this.pending
		if (!a) return nothing
		return html`<div class="confirm" role="alertdialog" aria-label=${t(this.lang, a)}><span>${t(this.lang, a)} <b>${s.name}</b>?</span>
			<button @click=${() => { this.pending = undefined }}>${t(this.lang, 'cancel')}</button>
			<button class=${a === 'stop' ? 'stop' : 'primary'} @click=${() => this.run(a)}>${t(this.lang, a)}</button></div>`
	}

	private refresh (run: () => void) {
		const label = t(this.lang, 'refresh')
		return html`<button type="button" class="tool" aria-label=${label} title=${label} @click=${run}>${icon('refresh', 15)}</button>`
	}

	private ranges (value: number, pick: (secs: number) => void) {
		return html`<select aria-label=${t(this.lang, 'range')} @change=${(e: Event) => pick(Number((e.target as HTMLSelectElement).value))}>
			${RANGES.map(r => html`<option value=${r} ?selected=${r === value}>${t(this.lang, 'last')} ${rangeText(r)}</option>`)}</select>`
	}

	private logView () {
		const lang = this.lang
		const telemetry = !!this.logSource
		const many = new Set((this.logs ?? []).map(l => l.instance)).size > 1
		const lines = telemetry
			? this.tlogs?.map(l => ({ time: l.time as string | null | undefined, kind: severityClass(l.severity), text: l.text, title: [l.severity, l.traceId && `trace ${l.traceId}`].filter(Boolean).join(' · ') }))
			: this.logs?.map(l => ({ time: l.time, kind: l.stream === 'stderr' ? 'warn' : '', text: many ? `${l.instance}  ${l.text}` : l.text, title: l.stream }))
		const sources = this.sources?.logs ?? []
		return html`
			<div class="filters">
				${sources.length ? html`<select aria-label=${t(lang, 'source')} title=${t(lang, 'source')} @change=${(e: Event) => { this.logSource = (e.target as HTMLSelectElement).value; this.loadLogs() }}>
					<option value=${PLATFORM} ?selected=${!this.logSource}>${t(lang, 'platformLogs')}</option>
					${sources.map(n => html`<option value=${n} ?selected=${n === this.logSource}>${n}</option>`)}
				</select>` : nothing}
				${telemetry ? this.ranges(this.since, secs => { this.since = secs; this.loadLinks(secs); this.loadLogs() }) : nothing}
				<select aria-label=${t(lang, 'lines')} @change=${(e: Event) => { this.tail = Number((e.target as HTMLSelectElement).value); this.loadLogs() }}>
					${TAILS.map(n => html`<option value=${n} ?selected=${n === this.tail}>${n} ${t(lang, 'lines')}</option>`)}
				</select>
				${this.refresh(() => this.loadLogs())}${telemetry ? toolLinks(this.links[this.since], 'logs', lang) : nothing}
				${telemetry ? html`<input type="search" aria-label=${t(lang, 'contains')} placeholder=${t(lang, 'contains')} .value=${this.filterText}
					@change=${(e: Event) => { this.filterText = (e.target as HTMLInputElement).value; this.loadLogs() }}>` : nothing}
				<label><input type="checkbox" .checked=${this.follow} @change=${(e: Event) => { this.follow = (e.target as HTMLInputElement).checked; if (this.follow) this.loadLogs() }}>${t(lang, 'follow')}</label>
			</div>
			${this.logsError ? html`<div class="error">${this.logsError}</div>` : nothing}
			${lines === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>`
				: !lines.length ? (this.logsError ? nothing : html`<div class="muted">${t(lang, 'noLogs')}</div>`)
				: html`<div class="logs">${lines.map(l => {
					const time = l.time ? localTime(l.time) : ''
					return html`<div class="log ${l.kind}" title=${[time, l.title].filter(Boolean).join(' · ')}><time>${time.slice(11)}</time><span>${l.text}</span></div>`
				})}</div>`}`
	}

	private metricsView () {
		const lang = this.lang
		if (!this.opsApi) return html`<div class="muted">${t(lang, 'noOps')}</div>`
		if (this.presets === undefined) return html`<div class="muted">${t(lang, 'loading')}</div>`
		const drawn = this.presets.filter(p => { const c = this.charts[p]; return c === undefined || typeof c === 'string' || c.some(x => x.points.length) })
		const without = this.presets.filter(p => !drawn.includes(p))
		// the same times in every chart
		const times = Object.values(this.charts).flatMap(c => typeof c === 'string' ? [] : c.flatMap(x => x.points.length ? [x.points[0][0], x.points.at(-1)![0]] : []))
		return html`<div class="filters">${this.ranges(this.range, secs => { this.range = secs; this.loadLinks(secs); this.loadMetrics() })}${this.refresh(() => this.loadMetrics())}${toolLinks(this.links[this.range], 'metrics', lang)}</div>
			${this.metricError ? html`<div class="error">${this.metricError}</div>` : nothing}
			${!this.presets.length && !this.metricError ? html`<div class="muted">${t(lang, 'noData')}</div>` : nothing}
			<div class="charts">${drawn.map(p => {
				const c = this.charts[p]
				return html`<div><h3>${presetTitle(lang, p)}</h3>${c === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>`
					: typeof c === 'string' ? html`<div class="error">${c}</div>`
					: html`<ov-chart .preset=${p} .series=${c} .colorOf=${() => seriesColor(0)} .from=${Math.min(...times)} .to=${Math.max(...times)} .lang=${lang}></ov-chart>`}</div>`
			})}</div>
			${without.length ? html`<p class="muted">${t(lang, 'noData')}: ${without.map(p => presetTitle(lang, p)).join(', ')}</p>` : nothing}`
	}

	private healthText (health: string) {
		return ['healthy', 'unhealthy', 'starting'].includes(health) ? t(this.lang, health as TextKey) : health
	}

	private overview (s: ServiceStatus) {
		const lang = this.lang
		const needs = missingDependencies(s)
		const { ready, current } = s.workload.replicas
		return html`
			${needs.length ? html`<div class="error">${t(lang, 'needs')}: ${needs.join(', ')}</div>` : nothing}
			${this.sees('resources') ? html`<section><h3>${t(lang, 'resources')}</h3>${this.uses(s)}</section>` : nothing}
			<section><h3>${t(lang, 'instances')} <span class="muted">${ready} ${t(lang, 'of')} ${current} ${t(lang, 'ready')}</span></h3>
				${s.instances?.length ? s.instances.map(i => html`<div class="item">
					<div class="line">${this.dot(i.state === 'running' ? 'running' : i.state === 'exited' ? 'stopped' : 'starting')}<span class="mono" title=${i.name}>${i.name}</span></div>
					<div class="facts"><span>${t(lang, 'state')} <b>${i.state === 'running' ? t(lang, 'running') : i.state === 'exited' ? t(lang, 'stopped') : i.state}</b></span>
						${i.health ? html`<span>${t(lang, 'health')} <b>${this.healthText(i.health)}</b></span>` : nothing}
						<span>${t(lang, 'restarts')} <b>${i.restarts}</b></span>${s.sources && s.sources.length > 1 && i.source ? html`<span>source <b>${i.source}</b></span>` : nothing}</div>
				</div>`) : html`<div class="muted">${t(lang, 'none')}</div>`}</section>`
	}

	/** What it uses now: a line each, with its last samples or its share */
	private uses (sv: ServiceStatus) {
		const lang = this.lang
		if (!sv.supervised) return html`<div class="muted">${t(lang, sv.inStage === false ? 'notInStage' : 'notSupervised')}</div>`
		if (this.statsError) return html`<div class="error">${this.statsError}</div>`
		if (this.stats === undefined) return html`<div class="muted">${t(lang, 'loading')}</div>`
		if (!this.stats.length) return html`<div class="muted">${t(lang, 'notRunning')}</div>`
		const s = totalOf(this.stats)
		const share = s.memoryBytes != null && s.memoryLimitBytes ? s.memoryBytes / s.memoryLimitBytes * 100 : undefined
		const pair = (label: TextKey, a: TextKey, x: number | null | undefined, b: TextKey, y: number | null | undefined) => html`<div class="use"><span class="muted">${t(lang, label)}</span>
			<span class="pairs"><span><span class="muted">${t(lang, a)}</span> ${formatBytes(x)}</span><span><span class="muted">${t(lang, b)}</span> ${formatBytes(y)}</span></span></div>`
		return html`<div class="uses">
			<div class="use"><span class="muted">${t(lang, 'cpu')}</span><span>${sparkline(this.history.cpu, seriesColor(0))}</span><b>${formatValue(s.cpuPercent, 'percent')}</b></div>
			<div class="use"><span class="muted">${t(lang, 'memory')}</span><span>${share === undefined ? nothing : html`<div class="bar"><span style="width:${Math.min(100, share).toFixed(1)}%"></span></div>`}</span><b>${formatBytes(s.memoryBytes)}</b>
				${share === undefined ? nothing : html`<small>${share.toFixed(1)} % ${t(lang, 'of')} ${formatBytes(s.memoryLimitBytes)}</small>`}</div>
			${pair('network', 'received', s.networkRxBytes, 'sent', s.networkTxBytes)}
			${pair('disk', 'read', s.blockReadBytes, 'written', s.blockWriteBytes)}
			<div class="use"><span class="muted">${t(lang, 'pids')}</span><span></span><b>${s.pids ?? '—'}</b></div>
		</div>`
	}

	/** What it depends on and what depends on it, each one a step to its own panel */
	private relationsView (s: ServiceStatus) {
		const lang = this.lang
		const relations = this.around?.topology.relations ?? []
		const stateOf = (id: string) => this.around?.status.services.find(x => x.id === id)?.workload.state
		const link = (r: TopologyRelation | undefined) => r?.label || (r ? t(lang, `r_${r.kind}` as TextKey) : '')
		const row = (id: string, state: string | undefined, required: boolean, what: string) => html`<button type="button" class="item" @click=${() => this.dispatchEvent(new CustomEvent('ov-select', { detail: { id } }))}>
			<span class="line">${this.dot(state ?? 'unknown')}<span class="mono" title=${id}>${id.split('/').slice(1).join('/') || id}</span><span class="end">${t(lang, (state ?? 'unknown') as TextKey)}</span></span>
			<span class="facts">${what ? html`<span>${what}</span>` : nothing}<span>${t(lang, required ? 'required' : 'optionalLink')}</span></span></button>`
		const users = [...new Map(relations.filter(r => r.to === s.id && r.from !== s.id).map(r => [r.from, r])).values()]
		return html`
			${this.aroundError ? html`<div class="error">${this.aroundError}</div>` : nothing}
			<section><h3>${t(lang, 'dependsOn')} <span class="muted">${s.dependencies.length}</span></h3>
				${s.dependencies.length ? s.dependencies.map(d => row(d.id, d.state, d.required, link(relations.find(r => r.from === s.id && r.to === d.id)))) : html`<div class="muted">${t(lang, 'none')}</div>`}</section>
			<section><h3>${t(lang, 'usedBy')} ${this.around ? html`<span class="muted">${users.length}</span>` : nothing}</h3>
				${!this.around ? (this.aroundError ? nothing : html`<div class="muted">${t(lang, 'loading')}</div>`)
					: users.length ? users.map(r => row(r.from, stateOf(r.from), r.required, link(r))) : html`<div class="muted">${t(lang, 'none')}</div>`}</section>`
	}

	private async copy (text: string) {
		try {
			await navigator.clipboard.writeText(text)
			this.copied = text
			setTimeout(() => { this.copied = undefined }, 1500)
		} catch { /* a page without permission for the clipboard: the text can still be selected */ }
	}

	/** Where it answers, each one with what opens it */
	private access (s: ServiceStatus) {
		const entries = s.inStage === false ? [] : this.entries?.(s) ?? []
		if (!entries.length) return nothing
		return html`<section><h3>${t(this.lang, 'access')}</h3>${entries.map(e => html`<button type="button" class="item" title=${`${t(this.lang, 'open')}: ${e.url}`}
			@click=${() => this.dispatchEvent(new CustomEvent('ov-open', { detail: { id: s.id, name: e.name } }))}><span class="line"><strong>${e.name}</strong><span class="tag">${e.protocol}</span><span class="mono muted">${e.url}</span></span></button>`)}</section>`
	}

	private detailsView (s: ServiceStatus) {
		const lang = this.lang
		const row = (label: TextKey, value: unknown, mono = false) => value === undefined || value === null || value === '' ? nothing
			: html`<dt>${t(lang, label)}</dt><dd class=${mono ? 'mono' : ''}>${value}</dd>`
		const attributes = Object.entries(s.attributes ?? {})
		const links = Object.entries(s.links ?? {})
		const networks = (s.instances ?? []).flatMap(i => i.networks.map(n => ({ ...n, instance: i.name })))
		const page = (url: string, text = url.replace(/^https?:\/\//i, '').replace(/\/$/, '')) => /^https?:\/\//i.test(url)
			? html`<a href=${url} target="_blank" rel="noopener noreferrer">${text}${icon('external', 12)}</a>` : text
		const chips = (names: string[] | undefined) => names?.length ? html`<span class="chips">${names.map(n => html`<span class="tag">${n}</span>`)}</span>` : undefined
		const pages = (['repositoryUrl', 'siteUrl', 'wikiUrl'] as const).filter(k => s[k])
		const informed = pages.length || s.license || s.protocols?.length || s.tags?.length
		return html`
			${informed ? html`<section><h3>${t(lang, 'information')}</h3><dl>
				${pages.map(k => row(k, page(s[k]!)))}
				${row('license', s.license && (s.license.url ? page(s.license.url, s.license.name) : s.license.name))}
				${row('protocols', chips(s.protocols))}${row('tags', chips(s.tags))}
			</dl></section>` : nothing}
			<section><h3>${t(lang, 'properties')}</h3><dl>
				<dt>ID</dt><dd class="mono">${s.id} <button type="button" class="copy" aria-label=${t(lang, 'copy')} title=${t(lang, this.copied === s.id ? 'copiedText' : 'copy')} @click=${() => this.copy(s.id)}>${icon('copy', 13)}</button>${this.copied === s.id ? html` <span class="muted" role="status">${t(lang, 'copiedText')}</span>` : nothing}</dd>
				${row('site', s.site)}${row('layer', s.layer)}${row('group', s.group)}${row('criticality', s.criticality)}
				${row('platform2', s.sources?.length || !s.platform ? undefined : (s.platform.name === s.platform.adapter ? s.platform.name : `${s.platform.name} (${s.platform.adapter})`))}
				${row('workload', s.platform && !s.sources?.length ? s.workload.name : undefined, true)}
			</dl></section>
			${s.sources?.length ? html`<section><h3>${t(lang, 'sources')}</h3><dl>${s.sources.map(x => html`<dt>${x.name}${x.name === x.adapter ? nothing : html` <span class="muted">${x.adapter}</span>`}</dt><dd><span class="mono">${x.workload}</span> ${this.dot(x.state)} ${t(lang, x.state)}</dd>`)}</dl></section>` : nothing}
			${s.ports?.length ? html`<section><h3>${t(lang, 'ports')}</h3><dl>${s.ports.map(p => html`<dt class="mono">${p.port}</dt><dd>${p.name ?? '—'}${p.protocol && p.protocol !== p.name ? html` <span class="muted">${p.protocol}</span>` : nothing}</dd>`)}</dl></section>` : nothing}
			${s.volumes?.length ? html`<section><h3>${t(lang, 'volumes')}</h3><dl>${s.volumes.map(v => html`<dt>${v.name}</dt><dd class="mono">${v.path ?? ''}${v.readOnly ? html` <span class="muted">${t(lang, 'readOnly')}</span>` : nothing}
				${v.mapped ? html`<div class="muted">${v.mapped.type ? `${v.mapped.type}: ` : ''}${v.mapped.source}</div>` : nothing}</dd>`)}</dl></section>` : nothing}
			${networks.length || s.networks?.length ? html`<section><h3>${t(lang, 'networks')}</h3><dl>${s.networks?.length ? html`<dt>${t(lang, 'belongs')}</dt><dd>${chips(s.networks)}</dd>` : nothing}${networks.map(n => html`<dt class="mono" title=${n.instance}>${n.address ?? '—'}</dt><dd class="mono">${n.name}</dd>`)}</dl></section>` : nothing}
			${links.length ? html`<section><h3>${t(lang, 'links')}</h3><dl>${links.map(([name, url]) => html`<dt>${name}</dt><dd>${page(url)}</dd>`)}</dl></section>` : nothing}
			${attributes.length ? html`<section><h3>${t(lang, 'attributes')}</h3><dl>${attributes.map(([k, v]) => html`<dt>${k}</dt><dd class="mono">${typeof v === 'object' ? JSON.stringify(v) : String(v)}</dd>`)}</dl></section>` : nothing}`
	}

	private viewOf (s: ServiceStatus) {
		switch (this.view) {
			case 'metrics': return this.metricsView()
			case 'logs': return s.supervised || this.logSource ? this.logView() : html`<div class="muted">${t(this.lang, 'notSupervised')}</div>`
			case 'alerts': return html`<ov-alerts barless .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken} .serviceId=${this.serviceId}></ov-alerts>`
			case 'traces': return html`<ov-traces .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken} .serviceId=${this.serviceId}></ov-traces>`
			case 'relations': return this.relationsView(s)
			case 'details': return this.detailsView(s)
			default: return html`${this.overview(s)}${this.access(s)}${allToolLinks(this.links[this.range]?.filter(l => this.sees(l.signal)), this.lang)}`
		}
	}

	/** ← and → go from a tab to the next */
	private key (e: KeyboardEvent, views: View[]) {
		const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
		if (!step) return
		e.preventDefault()
		this.open(views[(views.indexOf(this.view) + step + views.length) % views.length])
		this.updateComplete.then(() => this.renderRoot.querySelector<HTMLElement>('[role=tab][aria-selected=true]')?.focus())
	}

	override render () {
		const lang = this.lang
		const s = this.service
		const close = this.closable ? html`<button type="button" class="tool" aria-label=${t(lang, 'close')} title=${t(lang, 'close')} @click=${() => this.dispatchEvent(new CustomEvent('ov-close'))}>${icon('cancel', 16)}</button>` : nothing
		if (!this.serviceId) return html`<div class="body muted">${t(lang, 'select')}</div>`
		if (!s) {
			return html`<header><div class="line"><h2>${this.serviceId.split('/').slice(1).join('/') || this.serviceId}</h2><span class="tools">${close}</span></div></header>
				<div class="body">${this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`}</div>`
		}
		const state = s.workload.state
		const c = `var(--ov-${state}, ${COLORS[state as State] ?? COLORS.unknown})`
		const views = this.views()
		const marks = [s.protected && 'protected', s.stoppedOnPurpose && 'stoppedOnPurpose', s.inStage === false ? 'notInStage' : !s.supervised && 'notSupervised'].filter(Boolean) as TextKey[]
		return html`
			<header>
				<div class="line"><h2 title=${s.id}>${s.name}</h2>
					${s.inStage === false ? nothing : html`<span class="pill" style="color:${c};background:color-mix(in srgb, ${c} 14%, transparent)">${this.dot(state)}${t(lang, state)}</span>`}
					<span class="tools">${s.supervised ? this.controls(s) : nothing}${this.closable && s.supervised ? html`<span class="sep"></span>` : nothing}${close}</span></div>
				${s.description ? html`<div class="sub">${textOf(s.description, lang)}</div>` : nothing}
				${marks.length ? html`<div class="tags">${marks.map(m => html`<span class="tag">${t(lang, m)}</span>`)}</div>` : nothing}
				${this.confirmation(s)}
				${this.error ? html`<div class="error">${this.error}</div>` : nothing}
				${this.notice ? html`<div class="notice" role="status">${this.notice}</div>` : nothing}
			</header>
			<nav role="tablist" @keydown=${(e: KeyboardEvent) => this.key(e, views)}>${views.map(v => html`<button type="button" role="tab" aria-selected=${v === this.view ? 'true' : 'false'}
				tabindex=${v === this.view ? 0 : -1} @click=${() => this.open(v)}>${t(lang, v)}</button>`)}</nav>
			<div class="body" role="tabpanel" aria-label=${t(lang, this.view)} tabindex="0">${this.viewOf(s)}</div>
		`
	}
}

if (!customElements.get('ov-node')) customElements.define('ov-node', OvNode)

declare global {
	interface HTMLElementTagNameMap { 'ov-node': OvNode }
}
