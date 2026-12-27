// <ov-define>: a thing of the definition (a service, a view, a network…), there or new, in a tab: its form and its YAML, that are the
// same. oversight writes it in its file and supervises with it at once; if it can't be loaded, it says why and nothing changes.
import { createClient, type KnownService, type Thing, type ThingPart, type Things } from '@lambdaorm/oversight-ui'
import { css, html, LitElement, nothing, type TemplateResult } from 'lit'
import { at, BEGUN, choose, chosen, closed, type Field, FIELDS, type From, fromRows, goodName, local, type Map, opened, put, renamed, rows, type Section, text, WHOLE, withLocal, words, placed, seen, sees } from './define-fields.ts'
import { icon } from './icons.ts'
import './known-catalog.ts'
import { at as sourceAt, FIELDS as SOURCE_FIELDS, NAMES, withValue } from './source-fields.ts'
import { type Lang, t, type TextKey } from './texts.ts'
import type { Source } from '@lambdaorm/oversight-ui'

export class DefinePage extends LitElement {
	static override properties = {
		api: { type: String }, lang: { type: String }, section: { type: String }, name: { type: String }, getToken: { attribute: false }, things: { attribute: false }, groups: { attribute: false },
		thing: { state: true }, value: { state: true }, yaml: { state: true }, called: { state: true }, picked: { state: true }, busy: { state: true }, error: { state: true }, warnings: { state: true }, saved: { state: true }, asking: { state: true }, file: { state: true }
	}

	api = ''
	lang: Lang = 'en'
	section: Section = 'services'
	/** None: a new one */
	name = ''
	getToken?: () => string | undefined
	things?: Things
	/** The groups the services are in */
	groups: string[] = []
	private thing?: Thing
	/** The file that is seen, of the ones that say something of it */
	private file?: string
	private value: Map = {}
	/** What is written, while it is seen as YAML */
	private yaml?: string
	private called = ''
	/** Of a new service: what it starts from; false, from nothing */
	private picked?: KnownService | false
	private busy = false
	private error?: string
	private warnings: string[] = []
	private saved = false
	private asking = false
	/** What was read, or what a new one starts with */
	private original = '{}'
	private beforeYaml?: string
	/** What is typed in a field that isn't yet what is kept: a list after its comma, a row without its name */
	private drafts: Record<string, unknown> = {}

	static override styles = css`
		:host { display: block; max-width: 980px; padding: 8px 4px; font: 14px/1.45 system-ui, sans-serif; color: var(--ov-fg); }
		:host([hidden]) { display: none; }
		header { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 0 14px; }
		h2 { display: flex; align-items: center; gap: 8px; flex: 1; margin: 0; font-size: 18px; }
		h2 small { font-weight: 400; }
		h3 { margin: 18px 0 6px; font-size: 13px; }
		.fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px 16px; }
		.wide { grid-column: 1 / -1; }
		@media (max-width: 720px) { .fields { grid-template-columns: minmax(0, 1fr); } }
		label { display: flex; flex-direction: column; gap: 4px; }
		label > span { font-size: 13px; font-weight: 600; }
		label.flag { align-content: start; flex-direction: row; flex-wrap: wrap; align-items: center; gap: 0 8px; }
		label.flag small { flex-basis: 100%; }
		input:not([type=checkbox]), select, textarea { box-sizing: border-box; width: 100%; padding: 6px 9px; font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; }
		input[type=checkbox] { margin: 0; accent-color: var(--ov-accent); }
		textarea { min-height: 420px; font: 13px/1.5 ui-monospace, monospace; tab-size: 2; white-space: pre; resize: vertical; }
		table { width: 100%; border-collapse: collapse; }
		th { padding: 2px 4px; font-size: 12px; text-align: left; color: var(--ov-muted); }
		td { padding: 2px 4px; }
		td.do { width: 30px; }
		small, .muted { font-size: 12.5px; color: var(--ov-muted); }
		code { font: 12px ui-monospace, monospace; }
		button { padding: 6px 14px; font: inherit; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; cursor: pointer; }
		button.primary { color: var(--ov-on-accent, #fff); background: var(--ov-accent); border-color: var(--ov-accent); }
		button.tool { display: inline-flex; padding: 5px; }
		button.tool:hover { border-color: var(--ov-accent); }
		button[aria-pressed=true] { border-color: var(--ov-accent); color: var(--ov-accent); }
		button:disabled { opacity: .5; cursor: default; }
		:focus-visible { outline: 2px solid var(--ov-accent); outline-offset: -1px; }
		.actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 18px 0 14px; }
		.actions .end { margin-left: auto; }
		.result { margin: 0 0 10px; padding: 10px 14px; border: 1px solid var(--ov-border); border-left: 3px solid var(--ov-degraded, #d9822b); border-radius: 6px; overflow-wrap: anywhere; }
		.result.bad { border-left-color: var(--ov-blocked, #d64545); }
		.result p { margin: 4px 0 0; }
	`

	private tr (key: TextKey) { return t(this.lang, key) }
	private client () { return createClient(this.api, this.getToken) }
	private get isNew () { return !this.name }
	private get seen (): ThingPart | undefined { return this.thing?.parts.find(p => p.file === this.file) ?? this.thing?.parts[0] }

	override connectedCallback () {
		super.connectedCallback()
		if (this.isNew) this.begin(BEGUN[this.section] ?? {})
		else this.load()
	}

	private begin (value: Map) {
		this.value = value
		this.original = JSON.stringify(value)
		this.drafts = {}
	}

	async load () {
		// what the person is writing stays
		if (this.isNew || this.unsaved) return
		try {
			this.thing = await this.client().thing(this.section, this.name)
			this.error = undefined
			this.show(this.thing.parts.find(p => p.file === this.file) ?? this.thing.parts.find(p => p.editable) ?? this.thing.parts[0])
		} catch (e) {
			this.error = (e as Error).message
			// the ones that are always there start with nothing
			if (WHOLE.has(this.section) && (e as { status?: number }).status === 404) { this.thing = undefined; this.error = undefined; this.begin({}) }
		}
	}

	private show (part: ThingPart) {
		this.file = part.file
		this.begin(opened(this.section, part.value))
		// what has no form is seen as it is written
		const asYaml = this.yaml !== undefined || !this.hasForm
		this.yaml = this.beforeYaml = asYaml ? part.yaml : undefined
	}

	private get hasForm () { return this.section === 'sources' || !!FIELDS[this.section] }

	get unsaved () { return this.yaml !== undefined ? this.yaml !== (this.beforeYaml ?? '') : JSON.stringify(this.value) !== this.original || (this.isNew && !!this.called && !this.saved) }

	private change (value: Map) { this.value = value; this.saved = false; this.error = undefined; this.warnings = [] }
	private set (field: Field, to: unknown) { this.change(put(this.value, field.path, to)) }

	/** From the form to the YAML, and back */
	private async turn (toYaml: boolean) {
		if (toYaml === (this.yaml !== undefined)) return
		try {
			const same = !this.unsaved
			if (toYaml) {
				this.yaml = (await this.client().toYaml({ value: closed(this.section, this.value) })).yaml
				this.beforeYaml = same ? this.yaml : undefined
			} else {
				const { value } = await this.client().toYaml({ yaml: this.yaml! })
				this.value = opened(this.section, value)
				if (same) this.original = JSON.stringify(this.value)
				this.drafts = {}
				this.yaml = undefined
			}
			this.error = undefined
		} catch (e) { this.error = (e as Error).message }
	}

	private async pick (name?: string) {
		if (!name) { this.picked = false; return }
		try {
			const { service, definition } = await this.client().knownService(name)
			const { name: called, ...value } = definition
			this.value = value
			this.drafts = {}
			this.called = called as string
			this.picked = service
		} catch (e) { this.error = (e as Error).message }
	}

	private rename (to: string) {
		if (this.section === 'services') this.value = renamed(this.value, this.called, to)
		this.called = to
		this.error = undefined
	}

	private async save () {
		const form = this.renderRoot.querySelector('form')
		if (form && !form.reportValidity()) return
		const name = this.isNew ? this.called.trim() : this.name
		if (this.isNew && this.things?.sections[this.section]?.some(x => x.name === name)) { this.error = this.tr('alreadyThere'); return }
		this.busy = true
		this.error = undefined
		this.warnings = []
		const fresh = this.isNew
		try {
			const written = this.yaml !== undefined ? { yaml: this.yaml } : { value: closed(this.section, this.value) }
			const { warnings } = await this.client().saveThing(this.section, name, { ...written, file: this.seen?.file, revision: this.seen?.revision })
			this.warnings = warnings
			this.original = JSON.stringify(this.value)
			this.beforeYaml = this.yaml
			this.saved = true
			// again: another change starts from what the file has now
			if (!fresh) await this.load()
			this.dispatchEvent(new CustomEvent('ov-saved', { detail: { section: this.section, name, fresh, warnings } }))
		} catch (e) { this.error = (e as Error).message } finally { this.busy = false }
	}

	private async takeOut () {
		this.busy = true
		this.error = undefined
		try {
			const { warnings } = await this.client().deleteThing(this.section, this.name)
			this.begin({})
			this.yaml = this.beforeYaml = undefined
			this.dispatchEvent(new CustomEvent('ov-deleted', { detail: { section: this.section, name: this.name, warnings } }))
		} catch (e) { this.error = (e as Error).message } finally { this.busy = false; this.asking = false }
	}

	/** The names something may be filled with */
	private names (from: From): string[] {
		const of = (section: string) => this.things?.sections[section]?.map(x => x.name) ?? []
		return from === 'groups' ? this.groups : from === 'nodes' ? [...of('services'), ...of('nodes')] : of(from)
	}

	private input (f: Field, id: string, v: unknown, set: (to: unknown) => void, label?: string): TemplateResult {
		const kept = (typed: string, to: unknown) => { this.drafts = { ...this.drafts, [id]: typed }; set(to) }
		const typed = this.drafts[id] as string | undefined
		if (f.kind === 'flag') return html`<input type="checkbox" aria-label=${label ?? nothing} .checked=${v === true} @change=${(e: Event) => set((e.target as HTMLInputElement).checked)}>`
		if (f.kind === 'choice') {
			const all = [...new Set([...f.options!, ...v ? [text(v)] : []])]
			return html`<select aria-label=${label ?? nothing} ?required=${f.required} @change=${(e: Event) => set((e.target as HTMLSelectElement).value)}>${f.required ? nothing : html`<option value="" ?selected=${!v}></option>`}${all.map(o => html`<option value=${o} ?selected=${o === v}>${o}</option>`)}</select>`
		}
		const [shown, read]: [string, (typed: string) => unknown] = f.kind === 'words' ? [Array.isArray(v) ? v.map(text).join(', ') : '', words]
			: f.kind === 'sees' ? [sees(v), seen]
			: f.kind === 'chosen' ? [chosen(v), choose]
				: f.kind === 'local' ? [local(v, this.lang), to => withLocal(v, this.lang, to)]
					: f.kind === 'number' ? [text(v), to => to.trim() === '' ? undefined : Number.isNaN(Number(to)) ? to : Number(to)] : [text(v), to => to]
		const list = f.from && this.names(f.from)
		return html`<input aria-label=${label ?? nothing} ?required=${f.required} .value=${typed ?? shown} list=${list?.length ? `${id}-list` : nothing} autocomplete="off" spellcheck="false" inputmode=${f.kind === 'number' ? 'numeric' : nothing}
			@input=${(e: Event) => { const to = (e.target as HTMLInputElement).value; kept(to, read(to)) }}>${list?.length ? html`<datalist id=${`${id}-list`}>${list.map(x => html`<option value=${x}></option>`)}</datalist>` : nothing}`
	}

	private table (f: Field): TemplateResult {
		const columns: Field[] = f.kind === 'pairs' ? [{ path: 'key', label: 'name', required: true }, { path: 'value', label: 'valueOf' }] : f.columns!
		const id = `rows:${f.path}`
		const list = (this.drafts[id] as Map[] | undefined) ?? rows(at(this.value, f.path), f)
		const set = (next: Map[]) => {
			// what was typed in the cells is of the rows as they were
			const drafts = next.length === list.length ? this.drafts : Object.fromEntries(Object.entries(this.drafts).filter(([k]) => !k.startsWith(`${f.path}#`)))
			this.drafts = { ...drafts, [id]: next }
			this.set(f, fromRows(next, f))
		}
		const add = () => set([...list, {}])
		return html`<div class="wide"><h3>${this.tr(f.label)}</h3>${list.length ? html`<table><thead><tr>${columns.map(c => html`<th>${this.tr(c.label)}</th>`)}<th></th></tr></thead><tbody>${list.map((row, i) => html`<tr>
			${columns.map(c => html`<td>${this.input(c, `${f.path}#${i}.${c.path}`, row[c.path], to => set(list.map((r, j) => j === i ? placed(r, c, to) : r)), `${this.tr(f.label)} ${i + 1}: ${this.tr(c.label)}`)}</td>`)}
			<td class="do"><button type="button" class="tool" aria-label=${`${this.tr('remove')}: ${this.tr(f.label)} ${i + 1}`} title=${this.tr('remove')} @click=${() => set(list.filter((_, j) => j !== i))}>${icon('close', 14)}</button></td></tr>`)}</tbody></table>` : nothing}
			<button type="button" class="tool" aria-label=${`${this.tr('add')}: ${this.tr(f.label)}`} title=${this.tr('add')} @click=${add}>${icon('plus', 14)}</button>${f.columns?.some(c => c.kind === 'chosen') ? html` <small>${this.tr('chosenHint')}${f.hint ? ` ${this.tr(f.hint)}` : ''}</small>` : nothing}</div>`
	}

	private field (f: Field): TemplateResult {
		if (f.kind === 'rows' || f.kind === 'pairs') return this.table(f)
		const input = this.input(f, f.path, at(this.value, f.path), to => this.set(f, to))
		const hint = f.hint ? html`<small>${this.tr(f.hint)}</small>` : nothing
		if (f.kind === 'flag') return html`<label class="flag">${input}<span>${this.tr(f.label)}</span>${hint}</label>`
		return html`<label class=${f.kind === 'local' || f.kind === 'chosen' ? 'wide' : ''}><span>${this.tr(f.label)}</span>${input}${hint}</label>`
	}

	/** Of a new source, what it needs to be reached: the rest, and its test, are in its own tab */
	private source (): TemplateResult {
		const source = this.value as unknown as Source
		const set = (path: string, to: string | boolean) => this.change(withValue(source, path, to) as unknown as Map)
		return html`<label><span>${this.tr('adapter')}</span><select @change=${(e: Event) => this.change({ adapter: (e.target as HTMLSelectElement).value })}>${Object.entries(NAMES).map(([k, n]) => html`<option value=${k} ?selected=${k === source.adapter}>${n}</option>`)}</select></label>
			${(SOURCE_FIELDS[source.adapter] ?? []).map(f => f.flag ? html`<label class="flag"><input type="checkbox" .checked=${sourceAt(source, f.path) === 'true'} @change=${(e: Event) => set(f.path, (e.target as HTMLInputElement).checked)}><span>${this.tr(f.label)}</span></label>`
				: html`<label><span>${this.tr(f.label)}</span><input ?required=${f.required} placeholder=${f.placeholder} .value=${sourceAt(source, f.path)} autocomplete="off" spellcheck="false" @input=${(e: Event) => set(f.path, (e.target as HTMLInputElement).value)}><small>${this.tr(f.hint)}</small></label>`)}`
	}

	private nameField () {
		const hint: TextKey = this.section === 'observability' ? 'signalName' : 'nameHint'
		return html`<label class="wide"><span>${this.tr('name')}</span><input name="name" required .value=${this.called} autocomplete="off" spellcheck="false" @input=${(e: Event) => {
			const input = e.target as HTMLInputElement
			this.rename(input.value)
			input.setCustomValidity(!input.value || goodName(this.section, input.value) ? '' : this.tr(hint))
		}}><small>${this.tr(hint)}</small></label>`
	}

	override render () {
		const part = this.seen
		const title = html`<h2>${this.isNew ? this.called || this.tr('newOne') : this.name} <small class="muted">${this.tr(this.section === 'nodes' ? 'otherNodes' : this.section)}</small></h2>`
		if (this.isNew && this.section === 'services' && this.picked === undefined) {
			return html`<header>${title}</header><p class="muted">${this.tr('knownHint')}</p>${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : nothing}
				<ov-known .api=${this.api} .lang=${this.lang} .getToken=${this.getToken} @ov-pick=${(e: CustomEvent<{ name?: string }>) => this.pick(e.detail.name)}></ov-known>`
		}
		if (!this.isNew && !this.thing && !WHOLE.has(this.section)) return html`<header>${title}</header>${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : html`<p class="muted">${this.tr('loading')}</p>`}`
		const asYaml = this.yaml !== undefined || !this.hasForm
		const fixed = part && !part.editable
		const data = this.picked && this.picked.data
		return html`<header>${title}
				${this.hasForm ? html`<div role="group" aria-label=${this.tr('seenAs')}><button type="button" aria-pressed=${String(!asYaml)} @click=${() => this.turn(false)}>${this.tr('form')}</button> <button type="button" aria-pressed=${String(asYaml)} @click=${() => this.turn(true)}>YAML</button></div>` : nothing}</header>
			${(this.thing?.parts.length ?? 0) > 1 ? html`<label><span>${this.tr('inFiles')}</span><select ?disabled=${this.unsaved} @change=${(e: Event) => this.show(this.thing!.parts.find(p => p.file === (e.target as HTMLSelectElement).value)!)}>${this.thing!.parts.map(p => html`<option value=${p.file} ?selected=${p.file === part?.file}>${p.file}</option>`)}</select><small>${this.tr('inFilesHint')}</small></label><br>` : nothing}
			<form @submit=${(e: Event) => { e.preventDefault(); this.save() }}><div class="fields">
				${this.isNew ? this.nameField() : nothing}
				${asYaml ? html`<label class="wide"><span>YAML</span><textarea spellcheck="false" .value=${this.yaml ?? ''} @input=${(e: Event) => { this.yaml = (e.target as HTMLTextAreaElement).value; this.saved = false; this.error = undefined }}></textarea><small>${this.tr('yamlHint')}</small></label>`
					: this.section === 'sources' ? this.source() : FIELDS[this.section]!.map(f => this.field(f))}</div>
				${data ? html`<p class="muted">${this.tr('keepsData')} <code>${data}</code></p>` : nothing}
				<div class="actions"><button class="primary" ?disabled=${this.busy || !!fixed || !this.unsaved}>${this.tr('save')}</button>
					${this.saved && !this.unsaved ? html`<span class="muted" role="status">${this.tr('sourceSaved')}</span>` : nothing}
					${this.isNew || !this.thing ? nothing : this.asking ? html`<span class="end">${this.tr('deleteAsk')}</span><button type="button" @click=${() => { this.asking = false }}>${this.tr('cancel')}</button><button type="button" class="primary" ?disabled=${this.busy} @click=${() => this.takeOut()}>${this.tr('remove')}</button>`
						: html`<button type="button" class="end" ?disabled=${this.busy || !!fixed} @click=${() => { this.asking = true }}>${this.tr('remove')}</button>`}</div></form>
			${this.error ? html`<div class="result bad" role="alert">${this.error}</div>` : nothing}
			${this.warnings.length ? html`<div class="result" role="status"><strong>${this.tr('savedBut')}</strong>${this.warnings.map(w => html`<p>${w}</p>`)}</div>` : nothing}
			${part ? html`<p class="muted">${fixed ? html`${this.tr('notEditable')} ${part.why} ` : html`${this.tr('savedIn')} `}<code>${part.file}</code></p>` : nothing}`
	}
}

if (!customElements.get('ov-define')) customElements.define('ov-define', DefinePage)
