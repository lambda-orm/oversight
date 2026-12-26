// <ov-status>: the services of one oversight and their state, grouped by layer or, with `flat`, in one list, with search (docs/OVERSIGHT.md §12, a
// first version of <ov-nodes>). Properties: api (the base URL), getToken, lang, pollInterval (ms; 0 = never), search,
// barless (without its search and its refresh: a bar out of it has them).
// Theme: CSS variables --ov-bg, --ov-fg, --ov-muted, --ov-border, --ov-accent, --ov-font and one per state
// (--ov-running, --ov-starting, --ov-stopped, --ov-blocked, --ov-degraded, --ov-missing, --ov-unknown).
// Events: ov-status (detail: the status), ov-error (detail: { message, status }), ov-select (detail: the service).
import { LitElement, css, html, nothing } from 'lit'
import { createClient, OversightError, type TokenSource } from './client.ts'
import { byLayer, countByState, matches, missingDependencies, textOf } from './text.ts'
import { t } from './texts.ts'
import type { ServiceStatus, State, Status } from './types.ts'
import { COLORS } from './colors.ts'

const STATES: State[] = ['running', 'starting', 'degraded', 'blocked', 'stopped', 'missing', 'unknown']

export class OvStatus extends LitElement {
	static override properties = {
		api: { type: String },
		view: { type: String },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		getToken: { attribute: false },
		selected: { type: String },
		status: { state: true },
		error: { state: true },
		search: { type: String },
		barless: { type: Boolean },
		flat: { type: Boolean },
		loading: { state: true }
	}

	api = ''
	/** Only what this view shows */
	view?: string
	lang = 'en'
	pollInterval = 10000
	getToken?: TokenSource
	/** The id of the service shown as picked */
	selected?: string
	status?: Status
	error?: string
	search = ''
	barless = false
	/** One list by name, without the layers */
	flat = false
	loading = false
	private timer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); background: var(--ov-bg, transparent); }
		header { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; margin-bottom: 12px; }
		.title { font-weight: 600; }
		.muted { color: var(--ov-muted, #6b7785); }
		.chips { display: flex; gap: 6px; flex-wrap: wrap; }
		.chip { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border-radius: 999px; border: 1px solid var(--ov-border, #d9dee4); font-size: 12px; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex: none; }
		input { flex: 1; min-width: 160px; padding: 5px 8px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; }
		button { padding: 5px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; cursor: pointer; }
		button:hover { border-color: var(--ov-accent, #2f6fde); }
		h3 { margin: 16px 0 6px; font-size: 12px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); }
		table { width: 100%; border-collapse: collapse; }
		td, th { text-align: left; padding: 6px 8px; border-bottom: 1px solid var(--ov-border, #d9dee4); vertical-align: top; }
		th { font-weight: 500; font-size: 12px; color: var(--ov-muted, #6b7785); }
		th.layer { padding-top: 16px; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; }
		td.fit { white-space: nowrap; }
		tr.row { cursor: pointer; }
		tr.picked td { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 12%, transparent); }
		tr.row:hover td { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 6%, transparent); }
		.id { font-family: ui-monospace, monospace; font-size: 13px; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 12px; }
		.needs { color: var(--ov-blocked, #d64545); font-size: 12px; }
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if (['api', 'view'].some(p => changed.has(p) && changed.get(p) !== undefined)) this.load()
	}

	/** Reads the status now, then every pollInterval */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api) return
		this.abort = new AbortController()
		this.loading = true
		try {
			this.status = await createClient(this.api, this.getToken).status(this.abort.signal, this.view)
			this.error = undefined
			this.dispatchEvent(new CustomEvent('ov-status', { detail: this.status }))
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message || t(this.lang, 'unreachable')
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		} finally {
			this.loading = false
		}
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	private dot (state: State) {
		return html`<span class="dot" style="background: var(--ov-${state}, ${COLORS[state]})"></span>`
	}

	private row (s: ServiceStatus) {
		const needs = missingDependencies(s)
		const select = () => this.dispatchEvent(new CustomEvent('ov-select', { detail: s }))
		return html`<tr class="row ${s.id === this.selected ? 'picked' : ''}" @click=${select}>
			<td><div class="id">${s.id}</div><div class="muted">${textOf(s.description, this.lang)}</div></td>
			<td class="fit">${s.inStage === false ? html`<span class="muted">${t(this.lang, 'notInStage')}</span>` : html`<span class="chip">${this.dot(s.workload.state)}${t(this.lang, s.workload.state)}</span>
				${s.supervised ? nothing : html` <span class="muted">(${t(this.lang, 'remote')})</span>`}`}</td>
			<td class="fit">${s.supervised ? `${s.workload.replicas.ready}/${s.workload.replicas.current}` : '—'}</td>
			<td class="fit">${s.criticality ? html`<span class="chip">${s.criticality}</span>` : nothing}</td>
			<td>${needs.length ? html`<span class="needs">${t(this.lang, 'needs')}: ${needs.join(', ')}</span>` : nothing}</td>
		</tr>`
	}

	override render () {
		const st = this.status
		const lang = this.lang
		const services = st ? st.services.filter(s => matches(s, this.search, lang)) : []
		const counts = st ? countByState(st) : {}
		return html`
			<header>
				${st ? html`<span class="chip">${this.dot(st.state)}<span class="title">${t(lang, 'site')} ${st.site}</span></span>
					<span class="chips">${STATES.filter(s => counts[s]).map(s => html`<span class="chip">${this.dot(s)}${counts[s]} ${t(lang, s)}</span>`)}</span>` : nothing}
				${this.barless ? nothing : html`<input type="search" placeholder=${t(lang, 'search')} .value=${this.search} @input=${(e: Event) => { this.search = (e.target as HTMLInputElement).value }}>
				<button @click=${() => this.load()} ?disabled=${this.loading}>${t(lang, 'refresh')}</button>`}
			</header>
			${this.error ? html`<div class="error">${t(lang, 'unreachable')}: ${this.error}</div>` : nothing}
			${!st && !this.error ? html`<div class="muted">${t(lang, 'loading')}</div>` : nothing}
			${st && !services.length ? html`<div class="muted">${t(lang, 'noServices')}</div>` : nothing}
			${services.length ? html`<table>
				<thead><tr><th>${t(lang, 'service')}</th><th>${t(lang, 'state')}</th><th>${t(lang, 'replicas')}</th><th>${t(lang, 'criticality')}</th><th></th></tr></thead>
				${this.flat ? html`<tbody>${[...services].sort((a, b) => a.id.localeCompare(b.id)).map(s => this.row(s))}</tbody>` : byLayer(services).map(([layer, list]) => html`<tbody>
					<tr><th class="layer" colspan="5" scope="rowgroup">${textOf(list[0].layerName, lang) || layer || t(lang, 'otherLayer')}</th></tr>
					${list.map(s => this.row(s))}
				</tbody>`)}
			</table>` : nothing}
			${st?.undeclared.length ? html`<h3>${t(lang, 'undeclared')}</h3>
				<table><tbody>${st.undeclared.map(u => html`<tr><td class="id">${u.platform}/${u.workload}</td><td class="muted">${u.kind}</td></tr>`)}</tbody></table>` : nothing}
			${st ? Object.entries(st.platformErrors).map(([p, e]) => html`<div class="error">${t(lang, 'platform')} ${p}: ${e}</div>`) : nothing}
		`
	}
}

if (!customElements.get('ov-status')) customElements.define('ov-status', OvStatus)

declare global {
	interface HTMLElementTagNameMap { 'ov-status': OvStatus }
}
