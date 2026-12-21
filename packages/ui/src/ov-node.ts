// <ov-node>: one service of an oversight (docs/OVERSIGHT.md §12): its state, instances, dependencies and ports, the
// controls this caller may use (start / stop / restart, each confirmed; what it can't do says why) and its logs.
// Properties: api, getToken, lang, serviceId (attribute service-id), pollInterval (ms, the service; 0 = never).
// Events: ov-action (detail: { id, action }) after a control succeeds, ov-error (detail: { message, status }),
// ov-close (the close button, shown with the `closable` attribute).
import { LitElement, css, html, nothing } from 'lit'
import { createClient, type Action, type OversightError, type TokenSource } from './client.ts'
import { missingDependencies, textOf } from './text.ts'
import { t } from './texts.ts'
import { COLORS } from './colors.ts'
import type { LogLine, ServiceStatus, State } from './types.ts'

const ACTIONS: Action[] = ['start', 'restart', 'stop']
const TAILS = [100, 200, 500, 1000]

export class OvNode extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		serviceId: { type: String, attribute: 'service-id' },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		closable: { type: Boolean },
		getToken: { attribute: false },
		service: { state: true },
		error: { state: true },
		pending: { state: true },
		busy: { state: true },
		notice: { state: true },
		logs: { state: true },
		logsError: { state: true },
		tail: { state: true },
		follow: { state: true }
	}

	api = ''
	lang = 'en'
	serviceId = ''
	pollInterval = 5000
	closable = false
	getToken?: TokenSource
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
	private timer?: ReturnType<typeof setTimeout>
	private logTimer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		header { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 8px; }
		.name { font-weight: 600; font-size: 16px; font-family: ui-monospace, monospace; }
		.muted { color: var(--ov-muted, #6b7785); }
		.chip { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border-radius: 999px; border: 1px solid var(--ov-border, #d9dee4); font-size: 12px; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex: none; }
		.spacer { flex: 1; }
		.controls { display: flex; gap: 6px; flex-wrap: wrap; margin: 10px 0; align-items: center; }
		button, select { padding: 5px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; cursor: pointer; }
		button:hover:not([disabled]) { border-color: var(--ov-accent, #2f6fde); }
		button[disabled] { opacity: .45; cursor: not-allowed; }
		button.danger { border-color: var(--ov-blocked, #d64545); color: var(--ov-blocked, #d64545); }
		button.primary { background: var(--ov-accent, #2f6fde); border-color: var(--ov-accent, #2f6fde); color: #fff; }
		h3 { margin: 14px 0 6px; font-size: 12px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); display: flex; align-items: center; gap: 8px; }
		table { width: 100%; border-collapse: collapse; }
		td, th { text-align: left; padding: 4px 8px; border-bottom: 1px solid var(--ov-border, #d9dee4); vertical-align: top; font-size: 13px; }
		th { font-weight: 500; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin: 8px 0; }
		.notice { padding: 6px 10px; border-radius: 6px; background: color-mix(in srgb, var(--ov-running, #2e9b5e) 12%, transparent); margin: 8px 0; }
		dl { display: grid; grid-template-columns: max-content 1fr; gap: 2px 12px; margin: 0; font-size: 13px; }
		dt { color: var(--ov-muted, #6b7785); }
		dd { margin: 0; }
		pre { margin: 0; max-height: 420px; overflow: auto; padding: 8px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; font: 12px/1.45 ui-monospace, monospace; white-space: pre-wrap; word-break: break-all; background: color-mix(in srgb, var(--ov-fg, #1f2933) 3%, transparent); }
		.err { color: var(--ov-blocked, #d64545); }
		.time { color: var(--ov-muted, #6b7785); }
		label { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; text-transform: none; letter-spacing: 0; color: inherit; }
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		clearTimeout(this.logTimer)
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if ((changed.has('serviceId') && changed.get('serviceId') !== undefined) || (changed.has('api') && changed.get('api') !== undefined)) {
			this.service = undefined
			this.logs = undefined
			this.pending = undefined
			this.notice = undefined
			this.load()
		}
	}

	private client () { return createClient(this.api, this.getToken) }

	/** Reads the service and its logs now, then the service every pollInterval */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api || !this.serviceId) return
		this.abort = new AbortController()
		try {
			this.service = await this.client().service(this.serviceId, this.abort.signal)
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.logs === undefined && this.service?.capabilities !== undefined) this.loadLogs()
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	async loadLogs () {
		clearTimeout(this.logTimer)
		if (!this.serviceId) return
		const id = this.serviceId
		try {
			const lines = await this.client().logs(id, this.tail)
			if (id !== this.serviceId) return
			this.logs = lines
			this.logsError = undefined
			await this.updateComplete
			const pre = this.renderRoot.querySelector('pre')
			if (pre) pre.scrollTop = pre.scrollHeight
		} catch (e) {
			this.logs = []
			this.logsError = (e as Error).message
		}
		if (this.follow) this.logTimer = setTimeout(() => this.loadLogs(), 3000)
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
		this.loadLogs()
	}

	private dot (state: string) {
		const c = COLORS[state as State] ?? COLORS.unknown
		return html`<span class="dot" style="background: var(--ov-${state}, ${c})"></span>`
	}

	private controls (s: ServiceStatus) {
		const lang = this.lang
		if (this.pending) {
			const a = this.pending
			return html`<div class="controls">
				<span>${t(lang, a)} <b class="mono">${s.id}</b>?</span>
				<button class=${a === 'stop' ? 'danger' : 'primary'} @click=${() => this.run(a)}>${t(lang, 'confirm')}</button>
				<button @click=${() => { this.pending = undefined }}>${t(lang, 'cancel')}</button>
			</div>`
		}
		return html`<div class="controls">${ACTIONS.map(a => {
			const can = s.capabilities.includes(a)
			const why = s.unavailable[a]
			return html`<button class=${a === 'stop' ? 'danger' : ''} ?disabled=${!can || this.busy} title=${can ? t(lang, a) : why ?? ''}
				@click=${() => { this.pending = a }}>${t(lang, a)}</button>`
		})}</div>`
	}

	private logView () {
		const lang = this.lang
		const many = new Set((this.logs ?? []).map(l => l.instance)).size > 1
		return html`
			<h3>${t(lang, 'logs')}
				<select .value=${String(this.tail)} @change=${(e: Event) => { this.tail = Number((e.target as HTMLSelectElement).value); this.loadLogs() }}>
					${TAILS.map(n => html`<option value=${n} ?selected=${n === this.tail}>${n} ${t(lang, 'lines')}</option>`)}
				</select>
				<label><input type="checkbox" .checked=${this.follow} @change=${(e: Event) => { this.follow = (e.target as HTMLInputElement).checked; if (this.follow) this.loadLogs() }}>${t(lang, 'follow')}</label>
				<button @click=${() => this.loadLogs()}>${t(lang, 'refresh')}</button>
			</h3>
			${this.logsError ? html`<div class="error">${this.logsError}</div>` : nothing}
			${this.logs === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>`
				: !this.logs.length ? html`<div class="muted">${t(lang, 'noLogs')}</div>`
				: html`<pre>${this.logs.map(l => html`<span class=${l.stream === 'stderr' ? 'err' : ''}>${l.time ? html`<span class="time">${l.time.slice(0, 19).replace('T', ' ')} </span>` : nothing}${many ? html`<span class="time">${l.instance} </span>` : nothing}${l.text}
</span>`)}</pre>`}`
	}

	override render () {
		const lang = this.lang
		const s = this.service
		if (!this.serviceId) return html`<div class="muted">${t(lang, 'select')}</div>`
		if (!s) {
			return html`${this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`}`
		}
		const needs = missingDependencies(s)
		const container = s.attributes?.container
		return html`
			<header>
				<span class="name">${s.name}</span>
				<span class="chip">${this.dot(s.workload.state)}${t(lang, s.workload.state)}</span>
				${s.workload.health ? html`<span class="chip">${s.workload.health}</span>` : nothing}
				${s.protected ? html`<span class="chip">${t(lang, 'protected')}</span>` : nothing}
				${s.stoppedOnPurpose ? html`<span class="chip">${t(lang, 'stoppedOnPurpose')}</span>` : nothing}
				<span class="spacer"></span>
				${this.closable ? html`<button @click=${() => this.dispatchEvent(new CustomEvent('ov-close'))}>${t(lang, 'close')}</button>` : nothing}
			</header>
			${s.description ? html`<div class="muted">${textOf(s.description, lang)}</div>` : nothing}
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${this.notice ? html`<div class="notice">${this.notice}</div>` : nothing}
			${s.supervised ? this.controls(s) : nothing}
			<dl>
				<dt>id</dt><dd class="mono">${s.id}</dd>
				${s.layer ? html`<dt>${t(lang, 'layer')}</dt><dd>${s.layer}</dd>` : nothing}
				${s.group ? html`<dt>${t(lang, 'group')}</dt><dd>${s.group}</dd>` : nothing}
				${s.criticality ? html`<dt>${t(lang, 'criticality')}</dt><dd>${s.criticality}</dd>` : nothing}
				${s.platform ? html`<dt>${t(lang, 'platform2')}</dt><dd>${s.platform.name} (${s.platform.adapter}) · <span class="mono">${s.workload.name}</span>${container ? html` · <span class="mono">${String(container)}</span>` : nothing}</dd>` : nothing}
				<dt>${t(lang, 'replicas')}</dt><dd>${s.workload.replicas.ready}/${s.workload.replicas.current}</dd>
			</dl>
			${s.instances?.length ? html`<h3>${t(lang, 'instances')}</h3>
				<table><thead><tr><th>${t(lang, 'service')}</th><th>${t(lang, 'state')}</th><th>${t(lang, 'health')}</th><th>${t(lang, 'restarts')}</th><th>${t(lang, 'networks')}</th></tr></thead>
				<tbody>${s.instances.map(i => html`<tr><td class="mono">${i.name}</td><td>${this.dot(i.state === 'running' ? 'running' : i.state === 'exited' ? 'stopped' : 'starting')} ${i.state}</td>
					<td>${i.health ?? '—'}</td><td>${i.restarts}</td><td class="mono">${i.networks.map(n => `${n.name}${n.address ? ` ${n.address}` : ''}`).join(', ')}</td></tr>`)}</tbody></table>` : nothing}
			<h3>${t(lang, 'dependencies')}</h3>
			${s.dependencies.length ? html`<table><tbody>${s.dependencies.map(d => html`<tr><td class="mono">${d.id}</td><td>${this.dot(d.state)} ${t(lang, d.state)}</td><td class="muted">${d.required ? t(lang, 'required') : ''}</td></tr>`)}</tbody></table>`
				: html`<div class="muted">${t(lang, 'none')}</div>`}
			${needs.length ? html`<div class="error">${t(lang, 'needs')}: ${needs.join(', ')}</div>` : nothing}
			${s.ports?.length ? html`<h3>${t(lang, 'ports')}</h3><div class="mono">${s.ports.map(p => `${p.port}${p.name ? ` ${p.name}` : ''}`).join(' · ')}</div>` : nothing}
			${s.supervised ? this.logView() : nothing}
		`
	}
}

if (!customElements.get('ov-node')) customElements.define('ov-node', OvNode)

declare global {
	interface HTMLElementTagNameMap { 'ov-node': OvNode }
}
