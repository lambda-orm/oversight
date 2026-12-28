// <ov-services>: the element a portal includes for its services screen (docs/OVERSIGHT.md §12). Six tabs: Services
// (the list by layer, <ov-status>), Diagram (the graph, <ov-topology>), Current (what each one
// uses now, <ov-resources>), History (a chart per metric, <ov-history>), Traces
// (who calls whom and the latest traces between them, <ov-traces>), Alerts (<ov-alerts>) and Hosts (<ov-hosts>); the service picked in the
// first three opens next to the list (<ov-node>). Properties: api, opsApi (attribute ops-api, the
// `oversight ops` for logs and metrics; without it the platform's logs only), getToken, lang, pollInterval (the list's,
// ms), tab (services | diagram | current | history | traces | alerts | hosts; resources, its name until 0.4, is current). Below 900 px wide the detail goes under the list. Events: those of the
// elements, ov-tab (detail: { tab }), ov-view (detail: { view }) and ov-role (detail: { role }: only what that role of the view sees). With several views in the scenario, `view` is the one
// shown (by default its first), picked at the right of the tabs: every tab but Hosts has only its services. Above, <ov-toolbar> with what its tab offers; a page with its own gives it in
// `toolbar`, and it is that one that has it. A page that shows a view, or some tabs, apart: `pinned` (without the picker of the
// views) and `tabs` (the ones there are). `load()` reads again what is shown.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { keyed } from 'lit/directives/keyed.js'
import { createClient, type TokenSource } from './client.ts'
import { textOf } from './text.ts'
import { t } from './texts.ts'
import type { ServiceStatus, View } from './types.ts'
import './ov-status.ts'
import './ov-node.ts'
import './ov-resources.ts'
import './ov-history.ts'
import './ov-hosts.ts'
import './ov-alerts.ts'
import './ov-traces.ts'
import './ov-topology.ts'
import './ov-toolbar.ts'
import type { OvToolbar, Tools, ToolSearch } from './ov-toolbar.ts'

/** The width of the detail, in px: at first, and the least it and the list keep; the one the person leaves is remembered */
const DETAIL = 400
const DETAIL_MIN = 300
const LIST_MIN = 320
const DETAIL_KEY = 'oversight-ui.detail'
const savedWidth = () => { try { return Number(localStorage.getItem(DETAIL_KEY)) || DETAIL } catch { return DETAIL } }

export type Tab = 'services' | 'diagram' | 'current' | 'history' | 'traces' | 'alerts' | 'hosts'
const TABS: Tab[] = ['services', 'diagram', 'current', 'history', 'traces', 'alerts', 'hosts']

export class OvServices extends LitElement {
	static override properties = {
		api: { type: String },
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		tab: { type: String },
		view: { type: String },
		viewRole: { type: String, attribute: 'view-role' },
		getToken: { attribute: false },
		toolbar: { attribute: false },
		flat: { type: Boolean },
		pinned: { type: Boolean },
		pinnedRole: { type: Boolean, attribute: 'pinned-role' },
		tabs: { attribute: false },
		selected: { state: true },
		views: { state: true },
		tools: { state: true },
		search: { state: true },
		detail: { state: true }
	}

	api = ''
	opsApi = ''
	lang = 'en'
	pollInterval = 10000
	tab: Tab = 'services'
	/** The view shown; without it, the first one of the scenario */
	view?: string
	/** Of the view, only what this role of it sees; without it, all */
	viewRole?: string
	/** The views there are; nothing is drawn until it is known */
	private views?: View[]
	getToken?: TokenSource
	/** The bar of the page, instead of one here */
	toolbar?: OvToolbar
	/** The services in one list, without the layers */
	flat = false
	/** Its view is the one given: no other is offered */
	pinned = false
	/** So is its role */
	pinnedRole = false
	/** The tabs there are, the first one shown if `tab` isn't one of them */
	tabs: Tab[] = TABS
	selected?: string
	private tools: Tools = {}
	private search = ''
	private detail = savedWidth()

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		ov-toolbar { margin-bottom: 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; }
		nav { display: flex; gap: 4px; border-bottom: 1px solid var(--ov-border, #d9dee4); margin-bottom: 12px; }
		nav .look { margin-left: auto; display: inline-flex; flex-wrap: wrap; gap: 12px; }
		nav label { display: inline-flex; align-items: center; gap: 6px; color: var(--ov-muted, #6b7785); }
		nav select { font: inherit; color: var(--ov-fg, #1f2933); background: var(--ov-bg, #fff); border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 3px 6px; max-width: 260px; }
		nav button { padding: 6px 14px; border: none; border-bottom: 2px solid transparent; background: transparent; color: var(--ov-muted, #6b7785); font: inherit; cursor: pointer; margin-bottom: -1px; }
		nav button.on { color: var(--ov-fg, #1f2933); border-bottom-color: var(--ov-accent, #2f6fde); font-weight: 600; }
		.wrap { display: grid; grid-template-columns: minmax(0, 1fr); }
		.wrap.open { grid-template-columns: minmax(${unsafeCSS(LIST_MIN)}px, 1fr) 13px minmax(${unsafeCSS(DETAIL_MIN)}px, var(--detail)); }
		.grip { position: relative; cursor: col-resize; touch-action: none; outline: none; }
		.grip::before { content: ''; position: absolute; inset: 0 6px; background: transparent; border-radius: 1px; }
		.grip::after { content: ''; position: sticky; display: block; top: 40vh; width: 3px; height: 32px; margin: 120px auto 0; border-radius: 2px; background: var(--ov-border, #d9dee4); }
		.grip:hover::before, .grip:focus-visible::before, .grip.on::before { background: var(--ov-accent, #2f6fde); }
		.grip:hover::after, .grip:focus-visible::after, .grip.on::after { background: var(--ov-accent, #2f6fde); }
		.detail { position: sticky; top: 0; align-self: start; display: flex; min-width: 0; height: var(--ov-detail-height, calc(100vh - 118px)); min-height: 380px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; overflow: hidden; background: var(--ov-bg, #fff); }
		.detail ov-node { flex: 1; }
		@media (max-width: 900px) {
			.wrap.open { grid-template-columns: minmax(0, 1fr); gap: 16px; }
			.grip { display: none; }
			.detail { position: static; height: auto; min-height: 0; }
		}
	`

	private pick (id: string) { this.selected = id }

	override willUpdate () {
		if ((this.tab as string) === 'resources') this.tab = 'current'
		if (!this.tabs.includes(this.tab)) this.tab = this.tabs[0]
	}

	private get shown (): View | undefined {
		return this.views?.find(v => v.name === this.view) ?? this.views?.find(v => v.default) ?? this.views?.[0]
	}

	/** What its elements ask for, `view` or `view/role`: none, of an oversight that has no views */
	private get look (): string | undefined {
		const view = this.shown
		const role = view?.roles?.find(r => r.name === this.viewRole)
		return role ? `${view!.name}/${role.name}` : view?.name
	}

	private async loadViews () {
		const api = this.api
		// the elements say what is wrong with the API
		const views = await createClient(api, this.getToken).views().catch(() => [])
		if (api === this.api) this.views = views
	}

	/** Whether what was being arranged can be left */
	private leaves () {
		return !this.unsaved || confirm(t(this.lang, 'discard'))
	}

	private see (e: Event) {
		const select = e.target as HTMLSelectElement
		if (!this.leaves()) { select.value = this.shown?.name ?? ''; return }
		this.tools = {}
		this.view = select.value
		this.viewRole = undefined
		this.dispatchEvent(new CustomEvent('ov-view', { detail: { view: this.view } }))
	}

	private seeAs (e: Event) {
		const select = e.target as HTMLSelectElement
		if (!this.leaves()) { select.value = this.viewRole ?? ''; return }
		this.tools = {}
		this.viewRole = select.value || undefined
		// what was open may be of the ones it doesn't see
		this.selected = undefined
		this.dispatchEvent(new CustomEvent('ov-role', { detail: { role: this.viewRole } }))
	}

	/** Which view, and as who */
	private pickers () {
		const view = this.shown
		const views = !this.pinned && (this.views?.length ?? 0) > 1 ? this.views! : []
		const roles = this.pinnedRole ? [] : view?.roles ?? []
		if (!views.length && !roles.length) return nothing
		return html`<span class="look">
			${views.length ? html`<label>${t(this.lang, 'view')}<select title=${textOf(view?.description, this.lang)} @change=${this.see}>
				${views.map(v => html`<option value=${v.name} ?selected=${v.name === view?.name}>${textOf(v.title, this.lang) || v.name}</option>`)}</select></label>` : nothing}
			${roles.length ? html`<label>${t(this.lang, 'role')}<select title=${textOf(roles.find(r => r.name === this.viewRole)?.description, this.lang)} @change=${this.seeAs}>
				<option value="" ?selected=${!this.viewRole}>${t(this.lang, 'everyRole')}</option>
				${roles.map(r => html`<option value=${r.name} ?selected=${r.name === this.viewRole}>${textOf(r.title, this.lang) || r.name}</option>`)}</select></label>` : nothing}</span>`
	}

	private list () {
		const view = this.look
		switch (this.tab) {
			case 'current':
				return html`<ov-resources class="shown" barless .view=${view} .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<{ id: string }>) => this.pick(e.detail.id)}></ov-resources>`
			case 'diagram':
				return html`${keyed(view, html`<ov-topology class="shown" barless .view=${view ?? 'layers'} @ov-tools=${(e: CustomEvent<Tools>) => { this.tools = e.detail }} .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<ServiceStatus | undefined>) => { this.selected = e.detail?.id }}></ov-topology>`)}`
			case 'history':
				return html`<ov-history class="shown" barless .view=${view} .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}></ov-history>`
			case 'traces':
				return html`<ov-traces class="shown" barless .view=${view} .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}
					@ov-select=${(e: CustomEvent<{ id: string }>) => this.pick(e.detail.id)}></ov-traces>`
			case 'alerts':
				return html`<ov-alerts class="shown" barless .view=${view} .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}
					@ov-select=${(e: CustomEvent<{ id: string }>) => this.pick(e.detail.id)}></ov-alerts>`
			case 'hosts':
				return html`<ov-hosts class="shown" .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}></ov-hosts>`
			default:
				return html`<ov-status class="shown" barless .flat=${this.flat} .view=${view} .search=${this.search} .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<ServiceStatus>) => this.pick(e.detail.id)}></ov-status>`
		}
	}

	/** The detail's width, within what leaves room for the list, remembered */
	private setDetail (width: number) {
		const all = this.renderRoot.querySelector('.wrap')?.clientWidth ?? Infinity
		this.detail = Math.round(Math.max(DETAIL_MIN, Math.min(width, all - LIST_MIN - 13)))
		try { localStorage.setItem(DETAIL_KEY, String(this.detail)) } catch { /* a page without storage: until it is closed */ }
	}

	private resize = (e: PointerEvent) => {
		const grip = e.currentTarget as HTMLElement
		// what is seen may be less than what was left, in a narrower window
		const width = this.renderRoot.querySelector('.detail')?.getBoundingClientRect().width ?? this.detail
		const from = e.clientX
		e.preventDefault()
		grip.setPointerCapture(e.pointerId)
		grip.classList.add('on')
		const move = (m: PointerEvent) => this.setDetail(width + from - m.clientX)
		const end = () => {
			grip.classList.remove('on')
			grip.removeEventListener('pointermove', move)
			grip.removeEventListener('pointerup', end)
			grip.removeEventListener('pointercancel', end)
		}
		grip.addEventListener('pointermove', move)
		grip.addEventListener('pointerup', end)
		grip.addEventListener('pointercancel', end)
	}

	private resizeKey = (e: KeyboardEvent) => {
		const step = e.key === 'ArrowLeft' ? 24 : e.key === 'ArrowRight' ? -24 : 0
		if (!step) return
		e.preventDefault()
		this.setDetail(this.detail + step)
	}

	private go (tab: Tab) {
		if (tab === this.tab) return
		if (!this.leaves()) return
		this.tools = {}
		this.tab = tab
		this.dispatchEvent(new CustomEvent('ov-tab', { detail: { tab } }))
	}

	/** Reads again what is shown */
	load () { this.renderRoot.querySelector<HTMLElement & { load(): void }>('.shown')?.load() }

	/** Whether a diagram being arranged isn't saved */
	get unsaved () { return !!this.renderRoot.querySelector('ov-topology')?.unsaved }

	/** What the bar has now: the diagram gives its own tools; the rest, reading again */
	private offered (): { tools: Tools, search?: ToolSearch } {
		return {
			tools: { refresh: { run: () => this.load() }, ...this.tools },
			search: this.tab === 'services' ? { value: this.search, input: value => { this.search = value } } : undefined
		}
	}

	override updated (changed: Map<string, unknown>) {
		if (changed.has('api') && this.api) { this.views = undefined; this.loadViews() }
		if (this.toolbar) Object.assign(this.toolbar, { lang: this.lang }, { search: undefined }, this.offered())
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		if (this.toolbar) Object.assign(this.toolbar, { tools: {}, search: undefined })
	}

	override render () {
		const offered = this.offered()
		const open = !!this.selected && this.tab !== 'hosts' && this.tab !== 'history'
		return html`
			${this.toolbar ? nothing : html`<ov-toolbar .lang=${this.lang} .tools=${offered.tools} .search=${offered.search}></ov-toolbar>`}
			<nav>${this.tabs.map(tab => html`<button class=${tab === this.tab ? 'on' : ''}
				@click=${() => this.go(tab)}>${t(this.lang, tab)}</button>`)}
				${this.pickers()}</nav>
			<div class="wrap ${open ? 'open' : ''}" style="--detail:${this.detail}px">
				<div>${this.views ? this.list() : nothing}</div>
				${open ? html`<div class="grip" role="separator" aria-orientation="vertical" tabindex="0" aria-label=${t(this.lang, 'resizePanel')} title=${t(this.lang, 'resizePanel')}
					aria-valuenow=${this.detail} aria-valuemin=${DETAIL_MIN} @pointerdown=${this.resize} @dblclick=${() => this.setDetail(DETAIL)} @keydown=${this.resizeKey}></div>
				<div class="detail"><ov-node closable .look=${this.look} .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}
					.serviceId=${this.selected} @ov-close=${() => { this.selected = undefined }} @ov-select=${(e: CustomEvent<{ id: string }>) => this.pick(e.detail.id)}
					@ov-action=${() => this.renderRoot.querySelector('ov-status')?.load()}></ov-node></div>` : nothing}
			</div>`
	}
}

if (!customElements.get('ov-services')) customElements.define('ov-services', OvServices)

declare global {
	interface HTMLElementTagNameMap { 'ov-services': OvServices }
}
