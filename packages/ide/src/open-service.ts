// <ov-open-service>: a service opened by one of the protocols it speaks, in a tab: HTTP (a request and its answer, picked from
// its OpenAPI if it says where it is), SSE (its events as they come), WebSocket (messages both ways) and MCP (its tools,
// resources and prompts). Everything goes through the backend of the IDE, with the token of the connection, another one or none.
// Nothing is sent until the person asks for it.
import { css, html, LitElement, nothing } from 'lit'
import { base64url, viaProxy } from './proxy.ts'
import { type Lang, t, type TextKey } from './texts.ts'
import { type Entry, eventsOf, headersOf, httpOf, join, Mcp, type McpItem, type Operation, operationsOf, sample } from './transport.ts'

/** The most that is drawn of an answer, and of the messages of a stream */
const MOST = 500_000
const MESSAGES = 500
const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']

interface Message { way: 'in' | 'out' | 'note', text: string, name?: string, at: Date }
interface Answer { status: number, statusText: string, ms: number, size: number, headers: [string, string][], text: string, cut: boolean }
type McpKind = 'tools' | 'resources' | 'prompts'

const pretty = (text: string) => { try { return JSON.stringify(JSON.parse(text), null, 2) } catch { return text } }

export class OpenService extends LitElement {
	static override properties = {
		entry: { attribute: false }, lang: { type: String }, getToken: { attribute: false },
		url: { state: true }, method: { state: true }, headers: { state: true }, body: { state: true }, credential: { state: true }, other: { state: true }, error: { state: true }, busy: { state: true },
		answer: { state: true }, operations: { state: true }, messages: { state: true }, live: { state: true }, message: { state: true }, subprotocols: { state: true }, mcp: { state: true }, picked: { state: true }, args: { state: true }, result: { state: true }
	}

	entry?: Entry
	lang: Lang = 'en'
	getToken?: () => string | undefined
	private url = ''
	private method = 'GET'
	private headers = ''
	private body = ''
	private credential: 'connection' | 'other' | 'none' = 'connection'
	private other = ''
	private error?: string
	private busy = false
	private answer?: Answer
	private operations: Operation[] = []
	private messages: Message[] = []
	private live = false
	private message = ''
	private subprotocols = ''
	private mcp?: Awaited<ReturnType<Mcp['open']>>
	private client?: Mcp
	private picked?: { kind: McpKind, item: McpItem }
	private args = ''
	private result?: string
	private stop?: () => void

	static override styles = css`
		:host { display: block; font: 13px/1.45 system-ui, sans-serif; color: var(--ov-fg); }
		:host([hidden]) { display: none; }
		form, .bar { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 8px 10px; margin: 4px 0 12px; }
		label { display: flex; flex-direction: column; gap: 3px; font-size: 12px; color: var(--ov-muted); }
		.wide { flex: 1 1 320px; min-width: 0; }
		input, select, textarea, button { box-sizing: border-box; font: 13px/1.4 system-ui, sans-serif; color: var(--ov-fg); background: var(--ov-bg); border: 1px solid var(--ov-border); border-radius: 6px; padding: 5px 8px; }
		input.url, textarea, pre, .item { font-family: ui-monospace, monospace; font-size: 12.5px; }
		input.url, textarea { width: 100%; }
		textarea { min-height: 72px; resize: vertical; }
		button { cursor: pointer; }
		button:disabled { opacity: .5; cursor: default; }
		button.primary { color: var(--ov-on-accent, #fff); background: var(--ov-accent); border-color: var(--ov-accent); }
		:focus-visible { outline: 2px solid var(--ov-accent); outline-offset: -1px; }
		pre { margin: 0; padding: 10px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; border: 1px solid var(--ov-border); border-radius: 6px; }
		.error { margin: 0 0 12px; padding: 7px 10px; border-radius: 6px; color: var(--ov-blocked, #d64545); background: color-mix(in srgb, var(--ov-blocked, #d64545) 10%, transparent); overflow-wrap: anywhere; }
		.muted { color: var(--ov-muted); }
		.status { font-weight: 600; color: var(--ov-running, #2e9b5e); }
		.status.bad { color: var(--ov-blocked, #d64545); }
		details { margin: 0 0 10px; }
		summary { cursor: pointer; color: var(--ov-muted); }
		.messages { display: flex; flex-direction: column; border: 1px solid var(--ov-border); border-radius: 6px; }
		.messages:empty { display: none; }
		.messages > div { display: grid; grid-template-columns: 74px 18px minmax(0, 1fr); gap: 6px; padding: 5px 10px; }
		.messages > div + div { border-top: 1px solid var(--ov-border); }
		.messages pre { padding: 0; border: 0; border-radius: 0; }
		.out { background: color-mix(in srgb, var(--ov-accent) 8%, transparent); }
		.mcp { display: grid; grid-template-columns: minmax(200px, 300px) minmax(0, 1fr); gap: 16px; }
		.mcp h4 { margin: 10px 0 4px; font-size: 12px; color: var(--ov-muted); }
		.item { display: block; width: 100%; padding: 4px 8px; text-align: left; border-color: transparent; overflow: hidden; text-overflow: ellipsis; }
		.item:hover { border-color: var(--ov-border); }
		.item.on { background: color-mix(in srgb, var(--ov-accent) 16%, transparent); }
		@media (max-width: 900px) { .mcp { grid-template-columns: 1fr; } }
	`

	private tr (key: TextKey) { return t(this.lang, key) }

	private token () { return this.credential === 'connection' ? this.getToken?.() : this.credential === 'other' ? this.other || undefined : undefined }

	/** A request to the service, through the backend of the IDE */
	private fetch (address: string, init: RequestInit = {}) {
		const url = new URL(httpOf(address))
		const token = this.token()
		const headers = new Headers(headersOf(this.headers))
		new Headers(init.headers).forEach((value, name) => { headers.set(name, value) })
		if (token && !headers.has('authorization')) headers.set('Authorization', `Bearer ${token}`)
		// one that sends elsewhere isn't followed: the token is for this address
		return fetch(viaProxy(url.toString()) + url.search, { ...init, headers, redirect: 'manual', cache: 'no-store' })
	}

	override willUpdate (changed: Map<string, unknown>) {
		if (changed.has('entry') && this.entry) this.url = this.entry.url
	}

	override updated (changed: Map<string, unknown>) {
		if (changed.has('entry') && this.entry?.docs) this.readApi(join(this.entry.url, this.entry.docs))
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		this.stop?.()
	}

	/** Its OpenAPI is read by itself: a GET of what the scenario says */
	private async readApi (docs: string) {
		try {
			const response = await this.fetch(docs)
			if (response.ok) this.operations = operationsOf(await response.json())
		} catch { /* without it, the path is written */ }
	}

	private async run (what: () => Promise<void>) {
		this.error = undefined
		this.busy = true
		try { await what() } catch (e) { if ((e as Error).name !== 'AbortError') this.error = (e as Error).message }
		this.busy = false
	}

	private refused = async (response: Response) => {
		if (response.type === 'opaqueredirect') return 'a redirect: it is not followed'
		return `${response.status} ${response.statusText} ${(await response.text()).slice(0, 300)}`
	}

	private send = (e: Event) => {
		e.preventDefault()
		this.run(async () => {
			this.answer = undefined
			const start = performance.now()
			const withBody = this.body.trim() && !['GET', 'HEAD'].includes(this.method)
			const json = withBody && !/^content-type\s*:/im.test(this.headers) ? { 'Content-Type': 'application/json' } : undefined
			const response = await this.fetch(this.url, { method: this.method, headers: json, body: withBody ? this.body : undefined })
			if (response.type === 'opaqueredirect') throw new Error(await this.refused(response))
			const text = await response.text()
			this.answer = {
				status: response.status, statusText: response.statusText, ms: Math.round(performance.now() - start), size: new Blob([text]).size, headers: [...response.headers],
				text: text.length > MOST ? text.slice(0, MOST) : pretty(text), cut: text.length > MOST
			}
		})
	}

	private say (way: Message['way'], text: string, name?: string) { this.messages = [{ way, text: pretty(text), name, at: new Date() }, ...this.messages].slice(0, MESSAGES) }

	private listen = () => this.run(async () => {
		const abort = new AbortController()
		this.stop = () => { abort.abort(); this.live = false; this.stop = undefined }
		const response = await this.fetch(this.url, { headers: { Accept: 'text/event-stream' }, signal: abort.signal })
		if (!response.ok || !response.body || !response.headers.get('content-type')?.includes('text/event-stream')) {
			const why = await this.refused(response)
			this.stop()
			throw new Error(why)
		}
		this.live = true
		this.say('note', this.tr('connected'))
		;(async () => {
			try { for await (const event of eventsOf(response.body!)) this.say('in', event.data, event.event) } catch (e) { if ((e as Error).name !== 'AbortError') this.error = (e as Error).message }
			this.live = false
			this.say('note', this.tr('closed'))
		})()
	})

	private socket?: WebSocket
	private dial = () => this.run(async () => {
		const url = new URL(httpOf(this.url))
		const token = this.token()
		const own = this.subprotocols.split(',').map(x => x.trim()).filter(Boolean)
		const socket = new WebSocket(viaProxy(url.toString()).replace(/^http/, 'ws') + url.search, ['oversight', ...(token ? [`oversight.bearer.${base64url(token)}`] : []), ...own])
		this.socket = socket
		this.stop = () => socket.close()
		socket.onopen = () => { this.live = true; this.say('note', this.tr('connected')) }
		socket.onmessage = async e => this.say('in', typeof e.data === 'string' ? e.data : await (e.data as Blob).text())
		socket.onclose = e => {
			this.live = false
			this.stop = undefined
			this.say('note', `${this.tr('closed')} (${e.code}${e.reason ? `: ${e.reason}` : ''})`)
		}
	})

	private write = (e: Event) => {
		e.preventDefault()
		if (!this.live || !this.message.trim()) return
		this.socket?.send(this.message)
		this.say('out', this.message)
	}

	private hello = () => this.run(async () => {
		this.picked = undefined
		this.mcp = undefined
		this.client = new Mcp(init => this.fetch(this.url, init))
		this.mcp = await this.client.open()
	})

	private pick (kind: McpKind, item: McpItem) {
		this.picked = { kind, item }
		this.result = undefined
		this.error = undefined
		const required = item.inputSchema?.required ?? []
		const all = kind === 'prompts' ? Object.fromEntries((item.arguments ?? []).filter(a => a.required).map(a => [a.name, '']))
			: Object.fromEntries(Object.entries(sample(item.inputSchema) as object ?? {}).filter(([k]) => required.includes(k)))
		this.args = JSON.stringify(all, null, 2)
	}

	private call = (e: Event) => {
		e.preventDefault()
		const { kind, item } = this.picked!
		this.run(async () => {
			this.result = undefined
			let args: unknown = {}
			if (kind !== 'resources') {
				try { args = JSON.parse(this.args || '{}') } catch { throw new Error(this.tr('badJson')) }
				if (!args || typeof args !== 'object' || Array.isArray(args)) throw new Error(this.tr('badJson'))
			}
			const result = kind === 'tools' ? await this.client!.request('tools/call', { name: item.name, arguments: args })
				: kind === 'resources' ? await this.client!.request('resources/read', { uri: item.uri }) : await this.client!.request('prompts/get', { name: item.name, arguments: args })
			const shown = result as { structuredContent?: unknown, content?: { type: string, text?: string }[], contents?: { text?: string }[] }
			const texts = (shown.content ?? shown.contents)?.map(c => c.text)
			this.result = (shown.structuredContent ? JSON.stringify(shown.structuredContent, null, 2) : texts?.every(x => x !== undefined) ? texts.map(x => pretty(x!)).join('\n\n') : JSON.stringify(result, null, 2)).slice(0, MOST)
		})
	}

	private address () {
		return html`<label class="wide">${this.tr('address')}<input class="url" required spellcheck="false" .value=${this.url} ?disabled=${this.live} @input=${(e: Event) => { this.url = (e.target as HTMLInputElement).value }}></label>`
	}

	private credentials () {
		return html`<label>${this.tr('credential')}<select ?disabled=${this.live} @change=${(e: Event) => { this.credential = (e.target as HTMLSelectElement).value as 'none' }}>
			${([['connection', 'ofConnection'], ['other', 'otherToken'], ['none', 'noToken']] as const).map(([value, key]) => html`<option value=${value} ?selected=${this.credential === value}>${this.tr(key)}</option>`)}</select></label>
			${this.credential === 'other' ? html`<label>${this.tr('token')}<input type="password" autocomplete="off" .value=${this.other} @input=${(e: Event) => { this.other = (e.target as HTMLInputElement).value }}></label>` : nothing}`
	}

	private area (label: TextKey, value: string, input: (value: string) => void, hint?: string) {
		return html`<label class="wide">${this.tr(label)}<textarea spellcheck="false" placeholder=${hint ?? ''} .value=${value} @input=${(e: Event) => input((e.target as HTMLTextAreaElement).value)}></textarea></label>`
	}

	private choose = (e: Event) => {
		const { value } = e.target as HTMLSelectElement
		const operation = value ? this.operations[Number(value)] : undefined
		if (!operation) return
		this.method = operation.method
		this.url = join(this.entry!.url, operation.path)
		this.body = operation.body === undefined ? '' : JSON.stringify(operation.body, null, 2)
	}

	private http () {
		const a = this.answer
		return html`<form @submit=${this.send}>
			${this.operations.length ? html`<label style="flex-basis:100%">${this.tr('operation')}<select @change=${this.choose}><option value="">—</option>${this.operations.map((o, i) => html`<option value=${i}>${o.method} ${o.path}${o.summary ? ` · ${o.summary}` : ''}</option>`)}</select></label>` : nothing}
			<select aria-label="method" @change=${(e: Event) => { this.method = (e.target as HTMLSelectElement).value }}>${METHODS.map(m => html`<option .selected=${m === this.method}>${m}</option>`)}</select>
			${this.address()}${this.credentials()}<button class="primary" ?disabled=${this.busy}>${this.tr('send')}</button>
			<div style="flex-basis:100%"></div>${this.area('headers', this.headers, v => { this.headers = v }, this.tr('headersHint'))}
			${['GET', 'HEAD'].includes(this.method) ? nothing : this.area('body', this.body, v => { this.body = v })}</form>
			${a ? html`<div class="bar"><span class="status ${a.status >= 400 ? 'bad' : ''}">${a.status} ${a.statusText}</span><span class="muted">${a.ms} ms · ${a.size.toLocaleString()} B</span></div>
				<details><summary>${this.tr('headers')}</summary><pre>${a.headers.map(([k, v]) => `${k}: ${v}`).join('\n')}</pre></details>
				${a.cut ? html`<p class="muted">${this.tr('cut')}</p>` : nothing}<pre aria-label=${this.tr('answer')}>${a.text}</pre>` : nothing}`
	}

	private stream (start: () => void, more: unknown = nothing) {
		return html`<form @submit=${(e: Event) => { e.preventDefault(); if (this.live) this.stop?.(); else start() }}>${this.address()}${more}${this.credentials()}
			<button class=${this.live ? '' : 'primary'} ?disabled=${this.busy}>${this.tr(this.live ? 'disconnect' : 'connect')}</button></form>`
	}

	private log () {
		return html`${this.messages.length ? html`<div class="bar"><span class="muted">${this.live ? this.tr('connected') : this.tr('closed')} · ${this.messages.filter(m => m.way !== 'note').length}</span>
			<button type="button" @click=${() => { this.messages = [] }}>${this.tr('clear')}</button></div>` : nothing}
			<div class="messages" role="log">${this.messages.map(m => html`<div class=${m.way}><span class="muted">${m.at.toLocaleTimeString()}</span><span>${{ in: '↓', out: '↑', note: '·' }[m.way]}</span>
				<div>${m.name && m.name !== 'message' ? html`<strong>${m.name}</strong>` : nothing}<pre class=${m.way === 'note' ? 'muted' : ''}>${m.text}</pre></div></div>`)}</div>`
	}

	private websocket () {
		return html`${this.stream(this.dial, html`<label>${this.tr('subprotocols')}<input .value=${this.subprotocols} ?disabled=${this.live} @input=${(e: Event) => { this.subprotocols = (e.target as HTMLInputElement).value }}></label>`)}
			<form @submit=${this.write}>${this.area('message', this.message, v => { this.message = v })}<button class="primary" ?disabled=${!this.live}>${this.tr('send')}</button></form>${this.log()}`
	}

	private agent () {
		const m = this.mcp
		const p = this.picked
		return html`<form @submit=${(e: Event) => { e.preventDefault(); this.hello() }}>${this.address()}${this.credentials()}<button class="primary" ?disabled=${this.busy}>${this.tr('connect')}</button></form>
			${m ? html`<div class="mcp"><div><strong>${m.hello.serverInfo?.name}</strong> <span class="muted">${m.hello.serverInfo?.version}</span>
				${(['tools', 'resources', 'prompts'] as const).map(kind => m[kind].length ? html`<h4>${this.tr(kind)} (${m[kind].length})</h4>
					${m[kind].map(item => html`<button type="button" class="item ${p?.item === item ? 'on' : ''}" title=${item.description ?? ''} @click=${() => this.pick(kind, item)}>${item.name}</button>`)}` : nothing)}</div>
				<div>${p ? html`<h3>${p.item.title ?? p.item.name}</h3><p class="muted">${p.item.description}</p><form @submit=${this.call}>
					${p.kind === 'resources' ? nothing : this.area('args', this.args, v => { this.args = v })}<button class="primary" ?disabled=${this.busy}>${this.tr('call')}</button></form>
					${this.result !== undefined ? html`<pre>${this.result}</pre>` : nothing}` : html`<p class="muted" style="white-space:pre-wrap">${m.hello.instructions ?? ''}</p>`}</div></div>` : nothing}`
	}

	override render () {
		if (!this.entry) return html`<p class="muted">${this.tr('loading')}</p>`
		const error = this.error ? html`<p class="error" role="alert">${this.error}</p>` : nothing
		switch (this.entry.protocol) {
			case 'sse': return html`${this.stream(this.listen)}${error}${this.log()}`
			case 'websocket': return html`${error}${this.websocket()}`
			case 'mcp': return html`${error}${this.agent()}`
			default: return html`${error}${this.http()}`
		}
	}
}

if (!customElements.get('ov-open-service')) customElements.define('ov-open-service', OpenService)
