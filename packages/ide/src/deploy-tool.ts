// <ov-deploy-tool>: what runs the services (docker or kubernetes), in a tab: its settings, the test of its connection and its
// saving. oversight keeps it as written, with its variables, and it is oversight that reaches it, not the browser.
import { createClient, type DeployTool as Tool, type DeployToolConfig, type DeployToolTest } from '@lambdaorm/oversight-ui'
import { css, html, LitElement, nothing } from 'lit'
import { type Lang, t, type TextKey } from './texts.ts'
import { at, FIELDS, missingIn, withValue } from './deploy-fields.ts'

export class DeployToolPage extends LitElement {
	static override properties = {
		api: { type: String }, lang: { type: String }, getToken: { attribute: false },
		config: { state: true }, tool: { state: true }, busy: { state: true }, error: { state: true }, result: { state: true }, saved: { state: true }
	}

	api = ''
	lang: Lang = 'en'
	getToken?: () => string | undefined
	private config?: DeployToolConfig
	private tool: Tool = { adapter: 'docker' }
	/** What was written of the others, while one is chosen */
	private others: Record<string, Tool> = {}
	private busy?: 'test' | 'save'
	private error?: string
	private result?: DeployToolTest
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
		small, .muted { font-size: 12.5px; color: var(--ov-muted); }
		small { margin-top: 3px; }
		code { font: 12px ui-monospace, monospace; }
		button { padding: 6px 14px; font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; cursor: pointer; }
		button.primary { color: #fff; background: var(--ov-accent); border-color: var(--ov-accent); }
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
			this.config = await this.client().deployTool()
			if (this.config.deployTool) this.tool = this.config.deployTool
			this.error = undefined
		} catch (e) { this.error = (e as Error).message }
	}

	get unsaved () { return !!this.config && JSON.stringify(this.tool) !== JSON.stringify(this.config.deployTool ?? { adapter: 'docker' }) }

	private change (tool: Tool) { this.tool = tool; this.result = undefined; this.saved = false; this.error = undefined }

	private choose (adapter: string) {
		this.others[this.tool.adapter] = this.tool
		this.change(this.others[adapter] ?? (this.config?.deployTool?.adapter === adapter ? this.config.deployTool : { adapter }))
	}

	private async run (what: 'test' | 'save') {
		const form = this.renderRoot.querySelector('form')!
		if (!form.reportValidity()) return
		this.busy = what
		this.error = undefined
		this.saved = false
		const tool = this.tool
		try {
			if (what === 'test') {
				const result = await this.client().testDeployTool(tool)
				// of what is written now
				if (tool === this.tool) this.result = result
			} else {
				await this.client().saveDeployTool(tool)
				this.config = { ...this.config!, deployTool: tool }
				this.saved = true
				this.dispatchEvent(new CustomEvent('ov-saved'))
			}
		} catch (e) { this.error = (e as Error).message } finally { this.busy = undefined }
	}

	private told (r: DeployToolTest) {
		if (!r.ok) return html`<div class="result bad" role="alert"><strong>${this.tr('notReached')}</strong><p>${r.error}</p></div>`
		const has = r.services - r.missing.length
		return html`<div class="result ${r.missing.length || r.notes.length ? 'some' : ''}" role="status"><strong>${this.tr('reached')}</strong>${r.version ? html` · ${r.version}` : nothing}${r.hosts.length ? html` · ${r.hosts.join(', ')}` : nothing}
			<p>${this.tr('servicesThere')}: ${has}/${r.services}</p>
			${r.missing.length ? html`<p>${this.tr('missingThere')}: ${r.missing.join(', ')}</p>` : nothing}
			${r.notes.map(n => html`<p class="muted">${n}</p>`)}</div>`
	}

	override render () {
		const { tool, config } = this
		const title = html`<h2>${this.tr('deployTool')}</h2>`
		if (!config) return html`${title}${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : html`<p class="muted">${this.tr('loading')}</p>`}`
		const kinds = [...new Set(['docker', 'kubernetes', tool.adapter, config.deployTool?.adapter ?? 'docker'])]
		const lacking = missingIn(tool)
		return html`${title}<form @submit=${(e: Event) => { e.preventDefault(); this.run('test') }}>
			<fieldset>${kinds.map(k => html`<label class="kind"><input type="radio" name="adapter" value=${k} .checked=${k === tool.adapter} @change=${() => this.choose(k)}>${k === 'docker' ? 'Docker' : k === 'kubernetes' ? 'Kubernetes' : k}</label>`)}</fieldset>
			${(FIELDS[tool.adapter] ?? []).map(f => html`<label class="field"><span>${this.tr(f.label)}</span>
				<input name=${f.path} ?required=${f.required} placeholder=${f.placeholder} .value=${at(tool, f.path)} autocomplete="off" spellcheck="false" @input=${(e: Event) => this.change(withValue(this.tool, f.path, (e.target as HTMLInputElement).value))}>
				<small>${this.tr(f.hint)}</small></label>`)}
			<p class="muted">${this.tr('variablesHint')} <code>\${NAME}</code>, <code>\${NAME:default}</code></p>
			<div class="actions"><button type="button" ?disabled=${!!this.busy} @click=${() => this.run('test')}>${this.tr(this.busy === 'test' ? 'testing' : 'test')}</button>
				<button type="button" class="primary" ?disabled=${!!this.busy || !config.editable || !this.unsaved || lacking} @click=${() => this.run('save')}>${this.tr('save')}</button>
				${this.saved ? html`<span class="muted" role="status">${this.tr('toolSaved')}</span>` : nothing}</div>
			${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : nothing}
			${this.result ? this.told(this.result) : nothing}</form>
			<p class="muted">${config.why ? html`${this.tr('notEditable')} ${config.why}` : html`${this.tr('savedIn')} <code>${config.file}</code>`}</p>`
	}
}

if (!customElements.get('ov-deploy-tool')) customElements.define('ov-deploy-tool', DeployToolPage)
