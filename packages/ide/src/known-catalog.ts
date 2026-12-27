// <ov-known>: the services people commonly run, in cards by pages, with a search. A new service of the definition starts from one of
// them, or from nothing (event `ov-pick`, with its name or without it).
import { createClient, type KnownPage, type KnownService } from '@lambdaorm/oversight-ui'
import { css, html, LitElement, nothing } from 'lit'
import { type Lang, t, type TextKey } from './texts.ts'
import { words } from './tree.ts'

const PAGE = 20

export class KnownCatalog extends LitElement {
	static override properties = { api: { type: String }, lang: { type: String }, getToken: { attribute: false }, page: { state: true }, error: { state: true } }

	api = ''
	lang: Lang = 'en'
	getToken?: () => string | undefined
	private page?: KnownPage
	private error?: string
	private q = ''
	private category = ''
	private offset = 0
	private asked?: AbortController
	private waiting?: ReturnType<typeof setTimeout>

	static override styles = css`
		:host { display: block; }
		.bar { display: flex; flex-wrap: wrap; gap: 8px; margin: 0 0 12px; }
		input, select, button { font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; padding: 6px 10px; }
		input { flex: 1 1 220px; }
		button { cursor: pointer; }
		button:disabled { opacity: .5; cursor: default; }
		:focus-visible { outline: 2px solid var(--ov-accent); outline-offset: -1px; }
		ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 10px; margin: 0; padding: 0; list-style: none; }
		.card { display: grid; grid-template-columns: 36px minmax(0, 1fr); gap: 2px 10px; width: 100%; height: 100%; align-content: start; padding: 10px 12px; text-align: left; border-radius: 8px; }
		.card:hover { border-color: var(--ov-accent); background: color-mix(in srgb, var(--ov-accent) 8%, transparent); }
		.card img, .card .letters { grid-row: 1 / 4; width: 36px; height: 36px; border-radius: 6px; }
		/* some logos are black */
		.card img { box-sizing: border-box; padding: 4px; object-fit: contain; background: #fff; }
		.letters { display: grid; place-items: center; font-weight: 600; color: var(--ov-accent); background: color-mix(in srgb, var(--ov-accent) 14%, transparent); }
		small { font-size: 12px; color: var(--ov-muted); }
		.pager { display: flex; align-items: center; justify-content: flex-end; gap: 8px; margin: 12px 0 0; }
		.muted { color: var(--ov-muted); }
		.bad { color: var(--ov-blocked, #d64545); }
	`

	private tr (key: TextKey) { return t(this.lang, key) }
	override connectedCallback () { super.connectedCallback(); this.read() }
	override disconnectedCallback () { super.disconnectedCallback(); this.asked?.abort(); clearTimeout(this.waiting) }

	private async read () {
		this.asked?.abort()
		const asked = this.asked = new AbortController()
		try {
			this.page = await createClient(this.api, this.getToken).knownServices({ q: this.q.trim(), category: this.category, offset: this.offset, limit: PAGE }, asked.signal)
			this.error = undefined
		} catch (e) { if (!asked.signal.aborted) this.error = (e as Error).message }
	}

	private find (what: { q?: string, category?: string }) {
		Object.assign(this, what)
		this.offset = 0
		clearTimeout(this.waiting)
		this.waiting = setTimeout(() => this.read(), what.q === undefined ? 0 : 200)
	}

	private turn (step: number) { this.offset += step * PAGE; this.read() }
	private pick (name?: string) { this.dispatchEvent(new CustomEvent('ov-pick', { detail: { name } })) }

	private card (s: KnownService) {
		const category = this.page?.categories.find(c => c.name === s.category)
		return html`<li><button type="button" class="card" @click=${() => this.pick(s.name)}>
			${s.icon ? html`<img alt="" src=${`data:image/svg+xml,${encodeURIComponent(s.icon)}`}>` : html`<span class="letters" aria-hidden="true">${s.title.slice(0, 2)}</span>`}
			<strong>${s.title}</strong><span>${words(s.description, this.lang)}</span><small>${words(category?.title, this.lang)} · ${s.license.name}</small></button></li>`
	}

	override render () {
		const { page } = this
		const last = page ? Math.min(this.offset + PAGE, page.total) : 0
		return html`<div class="bar"><input type="search" aria-label=${this.tr('searchKnown')} placeholder=${this.tr('searchKnown')} @input=${(e: Event) => this.find({ q: (e.target as HTMLInputElement).value })}>
				<select aria-label=${this.tr('category')} @change=${(e: Event) => this.find({ category: (e.target as HTMLSelectElement).value })}><option value="">${this.tr('allCategories')}</option>${page?.categories.map(c => html`<option value=${c.name}>${words(c.title, this.lang)}</option>`)}</select>
				<button type="button" @click=${() => this.pick()}>${this.tr('fromNothing')}</button></div>
			${this.error ? html`<p class="bad" role="alert">${this.error}</p>` : nothing}
			${!page ? this.error ? nothing : html`<p class="muted">${this.tr('loading')}</p>` : page.services.length ? html`<ul>${page.services.map(s => this.card(s))}</ul>
				<div class="pager"><span class="muted" role="status">${this.offset + 1}–${last} / ${page.total}</span>
					<button type="button" ?disabled=${!this.offset} @click=${() => this.turn(-1)}>${this.tr('previous')}</button><button type="button" ?disabled=${last >= page.total} @click=${() => this.turn(1)}>${this.tr('next')}</button></div>`
				: html`<p class="muted" role="status">${this.tr('noneFound')}</p>`}`
	}
}

if (!customElements.get('ov-known')) customElements.define('ov-known', KnownCatalog)
