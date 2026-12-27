// <ov-source>: where services run (docker, kubernetes or a host), in a tab: how it is reached, by SSH too, which services it has,
// the test of its connection and its saving. oversight keeps it as written, with its variables, and it is oversight that
// reaches it, not the browser.
import { createClient, type Source, type SourceConfig, type SourceTest } from '@lambdaorm/oversight-ui'
import { css, html, LitElement, nothing } from 'lit'
import { type Lang, t, type TextKey } from './texts.ts'
import { begun, kindOf, type MappingKind, servicesOf, withNamed, withService, withServices } from './mapping.ts'
import { at, type Field, FIELDS, isRemote, missingIn, NAMES, REMOTE, SSH, withRemote, withValue } from './source-fields.ts'

export class SourcePage extends LitElement {
	static override properties = {
		api: { type: String }, lang: { type: String }, name: { type: String }, services: { attribute: false }, getToken: { attribute: false },
		config: { state: true }, source: { state: true }, busy: { state: true }, error: { state: true }, result: { state: true }, saved: { state: true }
	}

	api = ''
	lang: Lang = 'en'
	getToken?: () => string | undefined
	/** Its name in the definition */
	name = ''
	/** The names of the services of the domain */
	services: string[] = []
	private config?: SourceConfig
	private source: Source = { adapter: 'docker' }
	/** What was written of the others, while one is chosen */
	private others: Record<string, Source> = {}
	/** The SSH that was written, while it is in this machine */
	private ssh: unknown
	private busy?: 'test' | 'save'
	private error?: string
	private result?: SourceTest
	private saved = false

	static override styles = css`
		:host { display: block; max-width: 760px; padding: 8px 4px; font: 14px/1.45 system-ui, sans-serif; color: var(--ov-fg); }
		:host([hidden]) { display: none; }
		h2 { margin: 0 0 14px; font-size: 18px; }
		fieldset { display: flex; gap: 8px; margin: 0 0 16px; padding: 0; border: 0; }
		legend, label > span { margin-bottom: 4px; font-size: 13px; font-weight: 600; }
		.kind { display: flex; align-items: center; gap: 8px; padding: 8px 14px; border: 1px solid var(--ov-border); border-radius: 8px; cursor: pointer; }
		.kind:has(:checked) { border-color: var(--ov-accent); background: color-mix(in srgb, var(--ov-accent) 10%, transparent); }
		.kind input { margin: 0; accent-color: var(--ov-accent); }
		label.field { display: flex; flex-direction: column; margin: 0 0 14px; }
		.field input { box-sizing: border-box; width: 100%; padding: 6px 9px; font: 13px/1.4 ui-monospace, monospace; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; }
		.field.flag { flex-direction: row; flex-wrap: wrap; align-items: center; gap: 0 8px; }
		.field.flag input { width: auto; margin: 0; accent-color: var(--ov-accent); }
		.field.flag > span { margin: 0; }
		.field.flag small { flex-basis: 100%; }
		h3 { margin: 22px 0 8px; font-size: 14.5px; }
		select { padding: 5px 8px; font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; }
		table { width: 100%; margin: 8px 0; border-collapse: collapse; }
		th { padding: 4px 6px; font-size: 12.5px; text-align: left; color: var(--ov-muted); }
		td { padding: 3px 6px; border-top: 1px solid var(--ov-border); }
		td label { display: flex; align-items: center; gap: 8px; }
		td input[type=checkbox] { margin: 0; accent-color: var(--ov-accent); }
		td input:not([type=checkbox]) { box-sizing: border-box; width: 100%; padding: 4px 8px; font: 12.5px/1.4 ui-monospace, monospace; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; }
		small, .muted { font-size: 12.5px; color: var(--ov-muted); }
		small { margin-top: 3px; }
		code { font: 12px ui-monospace, monospace; }
		button { padding: 6px 14px; font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; cursor: pointer; }
		button.primary { color: var(--ov-on-accent, #fff); background: var(--ov-accent); border-color: var(--ov-accent); }
		button:disabled { opacity: .5; cursor: default; }
		:focus-visible { outline: 2px solid var(--ov-accent); outline-offset: -1px; }
		.actions { display: flex; align-items: center; gap: 8px; margin: 18px 0 14px; }
		.result { padding: 10px 14px; border: 1px solid var(--ov-border); border-left: 3px solid var(--ov-running, #2e9b5e); border-radius: 6px; overflow-wrap: anywhere; }
		.result.bad { border-left-color: var(--ov-blocked, #d64545); }
		.result.some { border-left-color: var(--ov-degraded, #d9822b); }
		.result p { margin: 4px 0 0; }
	`

	private tr (key: TextKey) { return t(this.lang, key) }
	private client () { return createClient(this.api, this.getToken) }

	override connectedCallback () { super.connectedCallback(); this.load() }

	async load () {
		// what the person is writing stays
		if (this.unsaved) return
		try {
			this.config = await this.client().source(this.name)
			if (this.config.source) this.source = this.config.source
			this.error = undefined
		} catch (e) { this.error = (e as Error).message }
	}

	get unsaved () { return !!this.config && JSON.stringify(this.source) !== JSON.stringify(this.config.source ?? { adapter: 'docker' }) }

	private change (source: Source) { this.source = source; this.result = undefined; this.saved = false; this.error = undefined }

	private choose (adapter: string) {
		this.others[this.source.adapter] = this.source
		const kept = this.config?.source?.adapter === adapter ? this.config.source : undefined
		// what it is called and which services it has don't depend on how it is reached
		const { title, mapping } = this.source
		this.change({ ...this.others[adapter] ?? kept ?? { adapter }, ...title === undefined ? {} : { title }, ...mapping === undefined ? {} : { mapping } })
	}

	private move (remote: boolean) {
		if (this.source.ssh !== undefined) this.ssh = this.source.ssh
		this.change(withRemote(this.source, remote, this.ssh))
	}

	/** What was found stays while the mapping is written: it is what it is written with */
	private map (source: Source) { this.source = source; this.saved = false; this.error = undefined }

	private chooseMapping (kind: MappingKind) {
		if (kind === 'found') return this.map(withNamed(this.source))
		const named = this.config?.mappings ?? {}
		if (kind === 'named') return this.map(withNamed(this.source, Object.keys(named)[0]))
		const from = typeof this.source.mapping === 'string' ? named[this.source.mapping] : undefined
		this.map(withServices(this.source, from ?? begun(this.services, this.result?.workloads ?? [])))
	}

	private async run (what: 'test' | 'save') {
		const form = this.renderRoot.querySelector('form')!
		if (!form.reportValidity()) return
		this.busy = what
		this.error = undefined
		this.saved = false
		const source = this.source
		try {
			if (what === 'test') {
				const result = await this.client().testSource(this.name, source)
				// of what is written now
				if (source === this.source) this.result = result
			} else {
				await this.client().saveSource(this.name, source)
				this.config = { ...this.config!, source }
				this.saved = true
				this.dispatchEvent(new CustomEvent('ov-saved'))
			}
		} catch (e) { this.error = (e as Error).message } finally { this.busy = undefined }
	}

	private told (r: SourceTest) {
		if (!r.ok) return html`<div class="result bad" role="alert"><strong>${this.tr('notReached')}</strong><p>${r.error}</p></div>`
		const has = r.services - r.missing.length
		return html`<div class="result ${r.missing.length || r.notes.length ? 'some' : ''}" role="status"><strong>${this.tr('reached')}</strong>${r.version ? html` · ${r.version}` : nothing}${r.hosts.length ? html` · ${r.hosts.join(', ')}` : nothing}
			<p>${this.tr('servicesThere')}: ${has}/${r.services}</p>
			${r.missing.length ? html`<p>${this.tr('missingThere')}: ${r.missing.join(', ')}</p>` : nothing}
			${r.notes.map(n => html`<p class="muted">${n}</p>`)}</div>`
	}

	private field (f: Field) {
		if (f.flag) {
			return html`<label class="field flag"><input type="checkbox" name=${f.path} .checked=${at(this.source, f.path) === 'true'} @change=${(e: Event) => this.change(withValue(this.source, f.path, (e.target as HTMLInputElement).checked))}>
				<span>${this.tr(f.label)}</span><small>${this.tr(f.hint)}</small></label>`
		}
		return html`<label class="field"><span>${this.tr(f.label)}</span>
			<input name=${f.path} ?required=${f.required} placeholder=${f.placeholder} .value=${at(this.source, f.path)} autocomplete="off" spellcheck="false" @input=${(e: Event) => this.change(withValue(this.source, f.path, (e.target as HTMLInputElement).value))}>
			<small>${this.tr(f.hint)}</small></label>`
	}

	private option (group: string, value: string, label: string, on: boolean, choose: () => void) {
		return html`<label class="kind"><input type="radio" name=${group} value=${value} .checked=${on} @change=${choose}>${label}</label>`
	}

	private mapping () {
		const { source, config } = this
		const kind = kindOf(source)
		const named = Object.keys(config?.mappings ?? {})
		const has = typeof source.mapping === 'string' ? config?.mappings[source.mapping] ?? {} : servicesOf(source)
		const kinds: [MappingKind, TextKey][] = [['found', 'mappingFound'], ...named.length || kind === 'named' ? [['named', 'mappingNamed'] as [MappingKind, TextKey]] : [], ['own', 'mappingOwn']]
		const fixed = kind === 'named'
		const rows = [...new Set([...this.services, ...Object.keys(has)])]
		return html`<h3>${this.tr('mapping')}</h3>
			<fieldset>${kinds.map(([k, label]) => this.option('mapping', k, this.tr(label), k === kind, () => this.chooseMapping(k)))}</fieldset>
			${fixed ? html`<select aria-label=${this.tr('mappingNamed')} @change=${(e: Event) => this.map(withNamed(this.source, (e.target as HTMLSelectElement).value))}>${[...new Set([...named, source.mapping as string])].map(n => html`<option value=${n} ?selected=${n === source.mapping}>${n}</option>`)}</select>` : nothing}
			${kind === 'found' ? html`<p class="muted">${this.tr('mappingFoundHint')}</p>` : html`<datalist id="workloads">${(this.result?.workloads ?? []).map(w => html`<option value=${w}></option>`)}</datalist>
				<table><thead><tr><th>${this.tr('services')}</th><th>${this.tr('calledThere')}</th></tr></thead><tbody>${rows.map(s => html`<tr>
					<td><label><input type="checkbox" .checked=${s in has} ?disabled=${fixed} @change=${(e: Event) => this.map(withService(this.source, s, (e.target as HTMLInputElement).checked))}>${s}</label></td>
					<td><input list="workloads" aria-label=${`${this.tr('calledThere')}: ${s}`} placeholder=${s} .value=${has[s] ?? ''} ?disabled=${fixed || !(s in has)} autocomplete="off" spellcheck="false" @input=${(e: Event) => this.map(withService(this.source, s, true, (e.target as HTMLInputElement).value))}></td></tr>`)}</tbody></table>`}`
	}

	override render () {
		const { source, config } = this
		const title = html`<h2>${this.name}</h2>`
		if (!config) return html`${title}${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : html`<p class="muted">${this.tr('loading')}</p>`}`
		const kinds = [...new Set([...Object.keys(NAMES), source.adapter, config.source?.adapter ?? 'docker'])]
		const remote = isRemote(source)
		return html`${title}<form @submit=${(e: Event) => { e.preventDefault(); this.run('test') }}>
			<fieldset>${kinds.map(k => this.option('adapter', k, NAMES[k] ?? k, k === source.adapter, () => this.choose(k)))}</fieldset>
			${REMOTE.has(source.adapter) ? html`<fieldset>${this.option('where', 'here', this.tr('here'), !remote, () => this.move(false))}${this.option('where', 'ssh', this.tr('bySsh'), remote, () => this.move(true))}</fieldset>` : nothing}
			${remote ? SSH.map(f => this.field(f)) : nothing}
			${(FIELDS[source.adapter] ?? []).map(f => this.field(f))}
			<p class="muted">${this.tr('variablesHint')} <code>\${NAME}</code>, <code>\${NAME:default}</code></p>
			${this.mapping()}
			<div class="actions"><button type="button" ?disabled=${!!this.busy} @click=${() => this.run('test')}>${this.tr(this.busy === 'test' ? 'testing' : 'test')}</button>
				<button type="button" class="primary" ?disabled=${!!this.busy || !config.editable || !this.unsaved || missingIn(source)} @click=${() => this.run('save')}>${this.tr('save')}</button>
				${this.saved ? html`<span class="muted" role="status">${this.tr('sourceSaved')}</span>` : nothing}</div>
			${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : nothing}
			${this.result ? this.told(this.result) : nothing}</form>
			<p class="muted">${this.tr('ofStages')} ${config.stages.join(', ') || '—'}. ${config.why ? html`${this.tr('notEditable')} ${config.why}` : html`${this.tr('savedIn')} <code>${config.file}</code>`}</p>`
	}
}

if (!customElements.get('ov-source')) customElements.define('ov-source', SourcePage)
