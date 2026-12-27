// <ov-traces>: a service's traces (docs/OVERSIGHT.md §7, §12), read from oversight-ops, which asks the scenario's traces
// source through its adapter (Tempo…): the latest ones it took part in, each with its duration as a bar, filtered by range,
// errors only and a minimum duration; picking one opens its waterfall (every span by start, nested by its parent, each
// service with its colour) and a span's attributes. Properties: opsApi (attribute ops-api), getToken, lang, serviceId
// (attribute service-id), traceId (attribute trace-id: open that trace). Without a serviceId, the traces of the services of
// `view`, read from `api` (all, without a view): who calls whom (<ov-calls>) and, by default, only the traces where one calls
// another; a call picked leaves the ones that have it. barless: without its own refresh. Events: ov-error, ov-select (detail: { id }).
import { LitElement, css, html, nothing } from 'lit'
import { createClient, createOpsClient, type OversightError, type TokenSource } from './client.ts'
import { seriesColor } from './chart.ts'
import { columnsOf } from './calls.ts'
import { sameCall } from './ov-calls.ts'
import { seesOf } from './text.ts'
import { t } from './texts.ts'
import type { Call, Span, ToolLink, Trace, Traces, TraceSummary } from './types.ts'
import { formatDuration, spanTree } from './traces.ts'
import { toolLinks } from './tool-links.ts'

const RANGES = [900, 3600, 21600, 86400, 604800]
const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : secs < 86400 ? `${secs / 3600} h` : `${secs / 86400} d`
const MIN_DURATIONS = [0, 10, 100, 500, 1000, 5000]

const clockOf = (ms: number) => {
	const d = new Date(ms)
	const p = (n: number, w = 2) => String(n).padStart(w, '0')
	return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`
}

/** The colour of each service of some calls: the same in the drawing and in what goes with it */
const colorsOf = (calls: Call[], more: string[] = []) => {
	const names = [...new Set([...calls.flatMap(c => [c.from.name, c.to.name]), ...more].filter(Boolean))].sort()
	return (name: string) => seriesColor(Math.max(0, names.indexOf(name)))
}

export class OvTraces extends LitElement {
	static override properties = {
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		serviceId: { type: String, attribute: 'service-id' },
		traceId: { type: String, attribute: 'trace-id' },
		getToken: { attribute: false },
		api: { type: String },
		view: { type: String },
		barless: { type: Boolean },
		between: { state: true },
		together: { state: true },
		picked: { state: true },
		list: { state: true },
		trace: { state: true },
		links: { state: true },
		span: { state: true },
		since: { state: true },
		errorsOnly: { state: true },
		minDuration: { state: true },
		operation: { state: true },
		health: { state: true },
		error: { state: true },
		loading: { state: true }
	}

	opsApi = ''
	lang = 'en'
	serviceId = ''
	traceId?: string
	getToken?: TokenSource
	/** The oversight whose services are asked for, without a serviceId */
	api = ''
	/** Only the ones of this view */
	view?: string
	/** The page has the refresh */
	barless = false
	/** Only the traces where a service calls another */
	between = true
	/** The calls of all the traces, and the services that couldn't be read */
	private together?: Traces
	/** Only the traces with this call */
	private picked?: Call
	list?: TraceSummary[]
	trace?: Trace
	/** Where the tools show what is seen: the traces of the service, or the open one */
	links: ToolLink[] = []
	span?: Span
	since = 3600
	errorsOnly = false
	minDuration = 0
	operation = ''
	/** Health checks shown */
	health = false
	error?: string
	loading = false
	private abort?: AbortController

	static override styles = css`
		:host { display: block; container-type: inline-size; font: 13px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 10px; }
		.bar .spacer { flex: 1; }
		input[type=search] { font: inherit; font-size: 12px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 4px 9px; min-width: 130px; }
		select, button { font: inherit; font-size: 12px; color: inherit; background: var(--ov-bg, transparent); border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 4px 9px; cursor: pointer; }
		button:hover { border-color: var(--ov-accent, #2f6fde); }
		label { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; }
		a { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--ov-accent, #2f6fde); }
		.muted { color: var(--ov-muted, #6b7785); }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		table { width: 100%; border-collapse: collapse; table-layout: fixed; }
		th { text-align: left; font-weight: 500; font-size: 11px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); padding: 6px 8px; border-bottom: 1px solid var(--ov-border, #d9dee4); }
		td { padding: 6px 8px; border-bottom: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 60%, transparent); vertical-align: middle; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
		tr.row { cursor: pointer; }
		tr.row:hover td { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 6%, transparent); }
		.n { text-align: right; font-variant-numeric: tabular-nums; }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		.dur { display: flex; align-items: center; gap: 8px; }
		.dur .track { flex: 1; height: 6px; border-radius: 3px; background: color-mix(in srgb, var(--ov-border, #d9dee4) 55%, transparent); overflow: hidden; }
		.dur .track span { display: block; height: 100%; border-radius: 3px; background: var(--ov-accent, #2f6fde); }
		.dur .track span.err { background: var(--ov-blocked, #d64545); }
		.dur b { font-weight: 500; font-variant-numeric: tabular-nums; min-width: 64px; text-align: right; }
		.badge { display: inline-block; padding: 0 6px; border-radius: 999px; font-size: 11px; line-height: 18px; background: color-mix(in srgb, var(--ov-blocked, #d64545) 14%, transparent); color: var(--ov-blocked, #d64545); }
		.ok { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: var(--ov-running, #2e9b5e); }
		.head { display: flex; flex-wrap: wrap; align-items: baseline; gap: 10px; margin-bottom: 8px; }
		.head h4 { margin: 0; font-size: 15px; font-weight: 600; }
		.facts { display: flex; flex-wrap: wrap; gap: 14px; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.facts b { color: var(--ov-fg, #1f2933); font-weight: 500; }
		.services { display: flex; flex-wrap: wrap; gap: 10px; margin: 6px 0 10px; font-size: 12px; }
		.services i { display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 4px; vertical-align: -1px; }
		.wf { border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; overflow: hidden; }
		.wf .scale, .wf .span { display: grid; grid-template-columns: minmax(180px, 38%) minmax(0, 1fr); }
		.wf .scale { font-size: 11px; color: var(--ov-muted, #6b7785); border-bottom: 1px solid var(--ov-border, #d9dee4); background: color-mix(in srgb, var(--ov-fg, #1f2933) 3%, transparent); }
		.wf .scale > div { padding: 5px 8px; }
		.wf .ticks { display: flex; justify-content: space-between; font-variant-numeric: tabular-nums; }
		.wf .span { cursor: pointer; border-bottom: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 50%, transparent); }
		.wf .span:last-child { border-bottom: none; }
		.wf .span:hover { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 5%, transparent); }
		.wf .span.on { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 11%, transparent); }
		.wf .label { padding: 4px 8px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-right: 1px solid var(--ov-border, #d9dee4); }
		.wf .label .svc { font-size: 11px; color: var(--ov-muted, #6b7785); margin-left: 6px; }
		.wf .label .kind { font-size: 10px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); margin-left: 6px; }
		.wf .lane { position: relative; height: 26px; }
		.wf .lane .b { position: absolute; top: 6px; height: 14px; min-width: 2px; border-radius: 2px; }
		.wf .lane .b.err { outline: 2px solid var(--ov-blocked, #d64545); outline-offset: 1px; }
		.wf .lane .t.in { color: #fff; top: 6px; font-size: 10.5px; font-weight: 600; text-shadow: 0 0 2px rgb(0 0 0 / .35); }
		.wf .lane .t { position: absolute; top: 5px; font-size: 11px; color: var(--ov-muted, #6b7785); font-variant-numeric: tabular-nums; white-space: nowrap; }
		.calls { margin: 4px 0 14px; padding: 10px 12px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; }
		.calls h4 { margin: 0 0 6px; font-size: 13px; font-weight: 600; }
		.attrs { margin-top: 12px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; padding: 10px 12px; }
		.attrs h5 { margin: 0 0 6px; font-size: 13px; font-weight: 600; display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
		dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 3px 14px; margin: 0; font-size: 12px; }
		dt { color: var(--ov-muted, #6b7785); font-family: ui-monospace, monospace; }
		dd { margin: 0; font-family: ui-monospace, monospace; word-break: break-all; }
		/* in a side panel: what matters of each trace; the waterfall, with the names over the bars */
		@container (max-width: 560px) {
			.spans, .path { display: none; }
			col.time { width: 74px !important; }
			col.status { width: 76px !important; }
			th, td { padding-left: 4px; padding-right: 4px; }
			.time .ms { display: none; }
			.wf .scale > div:first-child { display: none; }
			.wf .scale, .wf .span { grid-template-columns: minmax(0, 1fr); }
			.wf .label { border-right: none; padding-bottom: 0; }
		}
	`

	override connectedCallback () {
		super.connectedCallback()
		if (this.traceId) this.open(this.traceId)
		else this.search()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if (['serviceId', 'api', 'view'].some(p => changed.has(p) && changed.get(p) !== undefined)) {
			this.trace = undefined
			this.list = undefined
			this.together = undefined
			this.picked = undefined
			this.search()
		}
		if (changed.has('traceId') && changed.get('traceId') !== undefined && this.traceId) this.open(this.traceId)
	}

	private ops () { return createOpsClient(this.opsApi, this.getToken) }

	private fail (e: unknown) {
		if ((e as Error).name === 'AbortError') return
		this.error = (e as Error).message
		this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
	}

	/** Of several services, and not of one */
	private get several () { return !this.serviceId && !!this.api }

	/** Reads again what is shown */
	load () { return this.trace ? this.open(this.trace.traceId) : this.search() }

	async search () {
		if (!this.opsApi || (!this.serviceId && !this.api)) return
		this.abort?.abort()
		this.abort = new AbortController()
		this.loading = true
		const { signal } = this.abort
		this.loadLinks(signal)
		const options = { since: this.since, limit: 60, errors: this.errorsOnly, minDurationMs: this.minDuration || undefined, operation: this.operation || undefined, health: this.health }
		try {
			if (this.several) {
				const { services } = await createClient(this.api, this.getToken).status(signal, this.view)
				const together = await this.ops().tracesOf(services.filter(s => seesOf(s, 'traces')).map(s => s.id), { ...options, between: this.between }, signal)
				this.together = together
				this.list = together.traces
				if (!together.calls.some(c => sameCall(c, this.picked))) this.picked = undefined
			} else this.list = await this.ops().traces(this.serviceId, options, signal)
			this.error = undefined
		} catch (e) { this.fail(e); this.list ??= [] } finally { this.loading = false }
	}

	/** An older oversight-ops has none */
	private async loadLinks (signal: AbortSignal, trace?: string) {
		this.links = []
		if (!trace && !this.serviceId) return
		const links = await (trace ? this.ops().traceLinks(trace, signal) : this.ops().links(this.serviceId, this.since, signal)).catch(() => [])
		if (!signal.aborted) this.links = links
	}

	async open (id: string) {
		this.abort?.abort()
		this.abort = new AbortController()
		this.loading = true
		try {
			this.loadLinks(this.abort.signal, id)
			this.trace = await this.ops().trace(id, this.abort.signal)
			this.span = undefined
			this.error = undefined
		} catch (e) { this.fail(e) } finally { this.loading = false }
	}

	/** The services of a trace, in the order they are called */
	private path (x: TraceSummary) {
		const L = this.lang
		return columnsOf(x.calls ?? []).map((column, i) => html`${i ? html`<span class="muted"> → </span>` : nothing}${column.map((p, j) => html`${j ? ', ' : ''}${p.name
			? p.name : html`<span class="muted" title=${t(L, 'unknownCallerHint')}>${t(L, 'unknownCaller')}</span>`}`)}`)
	}

	/** Who calls whom in all of them */
	private callsView () {
		const L = this.lang
		const { calls = [], errors = {} } = this.together ?? {}
		const failed = Object.entries(errors)
		return html`${calls.length ? html`<section class="calls"><h4>${t(L, 'callsBetween')}</h4>
				<ov-calls .calls=${calls} .lang=${L} .picked=${this.picked} .colorOf=${colorsOf(calls)} @ov-call=${(e: CustomEvent<Call | undefined>) => { this.picked = e.detail }}
					@ov-select=${(e: CustomEvent) => this.dispatchEvent(new CustomEvent('ov-select', { detail: e.detail }))}></ov-calls></section>` : nothing}
			${failed.length ? html`<p class="muted" title=${failed.map(([id, why]) => `${id}: ${why}`).join('\n')}>${t(L, 'unread')}: ${failed.map(([id]) => id).join(', ')}</p>` : nothing}`
	}

	private listView () {
		const L = this.lang
		const several = this.several
		const picked = this.picked
		const list = picked ? this.list?.filter(x => x.calls?.some(c => sameCall(c, picked))) : this.list
		const max = Math.max(1, ...(list ?? []).map(x => x.durationMs))
		return html`
			<div class="bar">
				<select title=${t(L, 'since')} @change=${(e: Event) => { this.since = Number((e.target as HTMLSelectElement).value); this.search() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.since}>${t(L, 'last')} ${rangeText(r)}</option>`)}
				</select>
				<select title=${t(L, 'minDuration')} @change=${(e: Event) => { this.minDuration = Number((e.target as HTMLSelectElement).value); this.search() }}>
					${MIN_DURATIONS.map(d => html`<option value=${d} ?selected=${d === this.minDuration}>${d ? `≥ ${formatDuration(d)}` : t(L, 'anyDuration')}</option>`)}
				</select>
				<input type="search" placeholder=${t(L, 'operation')} .value=${this.operation} @change=${(e: Event) => { this.operation = (e.target as HTMLInputElement).value.trim(); this.search() }}>
				<label><input type="checkbox" .checked=${this.health} @change=${(e: Event) => { this.health = (e.target as HTMLInputElement).checked; this.search() }}>${t(L, 'healthChecks')}</label>
				<label><input type="checkbox" .checked=${this.errorsOnly} @change=${(e: Event) => { this.errorsOnly = (e.target as HTMLInputElement).checked; this.search() }}>${t(L, 'errorsOnly')}</label>
				${several ? html`<label><input type="checkbox" .checked=${this.between} @change=${(e: Event) => { this.between = (e.target as HTMLInputElement).checked; this.search() }}>${t(L, 'between')}</label>` : nothing}
				${picked ? html`<button @click=${() => { this.picked = undefined }}>${t(L, 'onlyCall')} ${picked.from.name ?? t(L, 'unknownCaller')} → ${picked.to.name} ✕</button>` : nothing}
				<span class="spacer"></span>
				${list ? html`<span class="muted">${list.length} ${t(L, 'tracesFound')}</span>` : nothing}
				${toolLinks(this.links, 'traces', L)}
				${this.barless ? nothing : html`<button @click=${() => this.search()}>${t(L, 'refresh')}</button>`}
			</div>
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${several ? this.callsView() : nothing}
			${list === undefined ? html`<div class="muted">${t(L, 'loading')}</div>`
				: !list.length ? this.error ? nothing : html`<div class="muted">${t(L, several && this.between ? 'noCalls' : 'noTraces')}</div>`
				: html`<table>
					<colgroup><col class="time" style="width:110px"><col>${several ? html`<col class="path" style="width:34%">` : nothing}<col style="width:${several ? '22%' : '34%'}"><col class="spans" style="width:64px"><col class="status" style="width:70px"></colgroup>
					<thead><tr><th>${t(L, 'time')}</th><th>${t(L, 'operation')}</th>${several ? html`<th class="path">${t(L, 'path')}</th>` : nothing}<th>${t(L, 'duration')}</th><th class="n spans">${t(L, 'spans')}</th><th class="n">${t(L, 'status')}</th></tr></thead>
					<tbody>${list.map(x => html`<tr class="row" @click=${() => this.open(x.traceId)} title=${x.traceId}>
						<td class="mono time">${clockOf(x.startMs).split('.')[0]}<span class="ms">.${clockOf(x.startMs).split('.')[1] ?? ''}</span></td>
						<td><b>${x.rootName || '—'}</b> ${several ? nothing : html`<span class="muted">${x.rootService}</span>`}</td>
						${several ? html`<td class="path">${this.path(x)}</td>` : nothing}
						<td><div class="dur"><div class="track"><span class=${x.errors ? 'err' : ''} style="width:${Math.max(1, x.durationMs / max * 100).toFixed(1)}%"></span></div><b>${formatDuration(x.durationMs)}</b></div></td>
						<td class="n spans">${x.spans}</td>
						<td class="n">${x.errors ? html`<span class="badge">${x.errors} ${t(L, 'errorsShort')}</span>` : html`<span class="ok" title="OK"></span>`}</td>
					</tr>`)}</tbody></table>`}`
	}

	private traceView (trace: Trace) {
		const L = this.lang
		const rows = spanTree(trace.spans)
		const t0 = Math.min(...trace.spans.map(s => s.startMs))
		const t1 = Math.max(...trace.spans.map(s => s.startMs + s.durationMs))
		const total = Math.max(t1 - t0, 0.001)
		// the one that calls another without spans is seen as that one: it is who takes that time
		const who = (s: Span) => s.to?.name ?? s.service
		const calls = trace.calls ?? []
		const services = [...new Set([...calls.flatMap(c => [c.from.name, c.to.name]), ...trace.spans.map(s => s.service)])].filter(s => !!s) as string[]
		// as in the list it comes from
		const color = colorsOf([...this.together?.calls ?? [], ...calls], services)
		const errors = trace.spans.filter(s => s.error).length
		const root = rows[0]?.span
		const pct = (v: number) => `${(v / total * 100).toFixed(3)}%`
		return html`
			<div class="bar">
				<button @click=${() => { this.trace = undefined; this.span = undefined; if (this.list) this.loadLinks((this.abort = new AbortController()).signal); else this.search() }}>← ${t(L, 'backToTraces')}</button>
				<span class="spacer"></span>
				${toolLinks(this.links, 'traces', L)}
				<button @click=${() => this.open(trace.traceId)}>${t(L, 'refresh')}</button>
			</div>
			<div class="head">
				<h4>${root?.name ?? trace.traceId}</h4>
				<span class="muted">${root?.service ?? ''}</span>
				${errors ? html`<span class="badge">${errors} ${t(L, 'errorsShort')}</span>` : nothing}
			</div>
			<div class="facts">
				<span>${t(L, 'duration')} <b>${formatDuration(total)}</b></span>
				<span>${t(L, 'spans')} <b>${trace.spans.length}</b></span>
				<span>${t(L, 'services')} <b>${services.length}</b></span>
				<span>${t(L, 'started')} <b>${new Date(t0).toLocaleString()}</b></span>
				<span>trace <b class="mono">${trace.traceId}</b></span>
			</div>
			${calls.length ? html`<section class="calls"><ov-calls .calls=${calls} .lang=${L} .colorOf=${color}
				@ov-select=${(e: CustomEvent) => this.dispatchEvent(new CustomEvent('ov-select', { detail: e.detail }))}></ov-calls></section>` : nothing}
			<div class="services">${services.map(s => html`<span><i style="background:${color(s)}"></i>${s}</span>`)}</div>
			<div class="wf">
				<div class="scale"><div>${t(L, 'operation')}</div><div class="ticks">${[0, 0.25, 0.5, 0.75, 1].map(f => html`<span>${formatDuration(total * f)}</span>`)}</div></div>
				${rows.map(({ span, depth }) => {
					const left = span.startMs - t0
					const right = left + span.durationMs
					// the duration after the bar; a bar that reaches the end has it inside (or before it, when narrow)
					const after = right / total < 0.8
					const inside = !after && span.durationMs / total > 0.18
					return html`<div class="span ${span === this.span ? 'on' : ''}" @click=${() => { this.span = span === this.span ? undefined : span }}>
						<div class="label" style="padding-left:${8 + depth * 14}px" title="${span.service}${span.to?.name ? ` → ${span.to.name}` : ''} · ${span.name}">
							${span.error ? html`<span class="badge">!</span> ` : nothing}${span.name}<span class="svc">${span.service}${span.to?.name ? html` → <b>${span.to.name}</b>` : nothing}</span>${span.kind ? html`<span class="kind">${span.kind}</span>` : nothing}
						</div>
						<div class="lane">
							<div class="b ${span.error ? 'err' : ''}" style="left:${pct(left)};width:${pct(span.durationMs)};background:${color(who(span))}"></div>
							<span class="t ${inside ? 'in' : ''}" style=${after ? `left:calc(${pct(right)} + 6px)` : inside ? `right:calc(${pct(total - right)} + 6px)` : `right:calc(${pct(total - left)} + 6px)`}>${formatDuration(span.durationMs)}</span>
						</div>
					</div>`
				})}
			</div>
			${this.span ? this.spanView(this.span, t0) : nothing}`
	}

	private spanView (s: Span, t0: number) {
		const L = this.lang
		const attrs = Object.entries(s.attributes).sort(([a], [b]) => a.localeCompare(b))
		return html`<div class="attrs">
			<h5>${s.name} <span class="muted">${s.service}</span>${s.error ? html`<span class="badge">${t(L, 'errorsShort')}</span>` : nothing}</h5>
			<dl>
				<dt>${t(L, 'duration')}</dt><dd>${formatDuration(s.durationMs)}</dd>
				<dt>${t(L, 'offset')}</dt><dd>${formatDuration(s.startMs - t0)}</dd>
				<dt>kind</dt><dd>${s.kind || '—'}</dd>
				<dt>span</dt><dd>${s.spanId}</dd>
				${s.parentId ? html`<dt>parent</dt><dd>${s.parentId}</dd>` : nothing}
				${s.statusMessage ? html`<dt>status</dt><dd>${s.statusMessage}</dd>` : nothing}
				${attrs.map(([k, v]) => html`<dt>${k}</dt><dd>${v}</dd>`)}
			</dl>
		</div>`
	}

	override render () {
		if (!this.opsApi) return html`<div class="muted">${t(this.lang, 'noTracesSource')}</div>`
		if (this.trace) return html`${this.error ? html`<div class="error">${this.error}</div>` : nothing}${this.traceView(this.trace)}`
		return this.listView()
	}
}

if (!customElements.get('ov-traces')) customElements.define('ov-traces', OvTraces)

declare global {
	interface HTMLElementTagNameMap { 'ov-traces': OvTraces }
}
