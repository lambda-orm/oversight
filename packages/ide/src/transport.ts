// How a service is opened by each protocol it speaks (docs/OVERSIGHT.md §12): where it answers, and what goes and comes.
// Without DOM: tested with node --test.
import type { ServiceStatus } from '@lambdaorm/oversight-ui'

export type Protocol = 'http' | 'sse' | 'websocket' | 'mcp'
/** What each one is called */
export const PROTOCOL: Record<Protocol, string> = { http: 'HTTP', sse: 'SSE', websocket: 'WebSocket', mcp: 'MCP' }

/** One way of opening a service */
export interface Entry { name: string, protocol: Protocol, /** http(s), of a WebSocket too: as the backend of the IDE reaches it */ url: string, docs?: string }

const KNOWN: Record<string, Protocol> = { http: 'http', https: 'http', rest: 'http', sse: 'sse', 'http+sse': 'sse', websocket: 'websocket', ws: 'websocket', wss: 'websocket', mcp: 'mcp' }
export const protocolOf = (text?: string | null): Protocol | undefined => KNOWN[(text ?? '').toLowerCase()]

/** A WebSocket's URL as the one of its first request */
export const httpOf = (url: string) => url.trim().replace(/^ws(s?):/i, 'http$1:')

/**
 * The ways of opening a service: its `endpoints`; without any, its ports, at its name (what the network of a compose or a
 * namespace resolves). What speaks none of the protocols known isn't opened.
 */
export const entriesOf = (service: Pick<ServiceStatus, 'name' | 'endpoints' | 'ports' | 'protocols'>): Entry[] => {
	const entries: Entry[] = []
	const add = (name: string, protocol: Protocol, url: string, docs?: string) => {
		let unique = name
		for (let i = 2; entries.some(e => e.name === unique); i++) unique = `${name} ${i}`
		entries.push({ name: unique, protocol, url, ...(docs ? { docs } : {}) })
	}
	if (service.endpoints?.length) {
		for (const e of service.endpoints) {
			const protocol = e.protocol ? protocolOf(e.protocol) : /^wss?:/i.test(e.url) ? 'websocket' : 'http'
			if (protocol && /^(https?|wss?):\/\//i.test(e.url)) add(e.name, protocol, httpOf(e.url), e.docs)
		}
		return entries
	}
	const ports = (service.ports ?? []).map(p => ({ ...p, speaks: protocolOf(p.name) === 'websocket' ? 'websocket' as const : protocolOf(p.protocol) })).filter(p => p.speaks)
	for (const p of ports) add(p.name ?? String(p.port), p.speaks!, `${/https/i.test(p.protocol ?? '') ? 'https' : 'http'}://${service.name}:${p.port}`)
	const first = entries.find(e => e.protocol === 'http')
	for (const protocol of new Set((service.protocols ?? []).map(protocolOf))) {
		if (protocol && first && !entries.some(e => e.protocol === protocol)) add(protocol, protocol, protocol === 'mcp' ? `${first.url}/mcp` : first.url)
	}
	return entries
}

/** `Name: value`, one per line */
export const headersOf = (text: string): Record<string, string> => Object.fromEntries(text.split('\n').map(line => /^\s*([^\s:]+)\s*:\s*(.*?)\s*$/.exec(line)).filter(m => !!m).map(m => [m[1], m[2]]))

export interface Event { event: string, data: string, id?: string }

/** The events of a stream (text/event-stream), as they come */
export async function * eventsOf (body: ReadableStream<Uint8Array>): AsyncGenerator<Event> {
	const reader = body.getReader()
	const decoder = new TextDecoder()
	let rest = ''
	let lines: string[] = []
	const take = (): Event | undefined => {
		const found: Event = { event: 'message', data: '' }
		const data: string[] = []
		for (const line of lines) {
			const [, field, value] = /^([^:]*):? ?(.*)$/s.exec(line)!
			if (field === 'data') data.push(value)
			else if (field === 'event') found.event = value
			else if (field === 'id') found.id = value
		}
		lines = []
		return data.length ? { ...found, data: data.join('\n') } : undefined
	}
	try {
		for (;;) {
			const { done, value } = await reader.read()
			if (done) return
			rest += decoder.decode(value, { stream: true })
			// a \r at the end may be half of a \r\n
			const parts = rest.split(/\r\n|\n|\r(?!$)/)
			rest = parts.pop()!
			for (const line of parts) {
				if (line) { lines.push(line); continue }
				const event = take()
				if (event) yield event
			}
		}
	} finally { reader.cancel().catch(() => {}) }
}

/** An operation of an OpenAPI */
export interface Operation { method: string, path: string, summary?: string, body?: unknown }

const METHODS = ['get', 'post', 'put', 'patch', 'delete', 'head', 'options']

type Schema = { $ref?: string, type?: string, properties?: Record<string, Schema>, items?: Schema, example?: unknown, default?: unknown, enum?: unknown[], required?: string[], allOf?: Schema[], oneOf?: Schema[], anyOf?: Schema[] }

/** Something of the shape of a schema, to start from */
export const sample = (schema: Schema | undefined, root: unknown = {}, depth = 0): unknown => {
	if (!schema || depth > 5) return null
	if (schema.$ref) return sample(schema.$ref.replace(/^#\//, '').split('/').reduce((at, key) => (at as Record<string, unknown>)?.[key], root) as Schema, root, depth + 1)
	const given = schema.example ?? schema.default ?? schema.enum?.[0]
	if (given !== undefined) return given
	const other = schema.allOf ?? schema.oneOf ?? schema.anyOf
	if (other?.length) return sample(other[0], root, depth + 1)
	if (schema.properties || schema.type === 'object') return Object.fromEntries(Object.entries(schema.properties ?? {}).map(([k, v]) => [k, sample(v, root, depth + 1)]))
	return { string: '', number: 0, integer: 0, boolean: false, array: [] }[schema.type ?? ''] ?? null
}

export const operationsOf = (api: unknown): Operation[] => {
	const paths = (api as { paths?: Record<string, Record<string, { summary?: string, requestBody?: { content?: Record<string, { schema?: Schema, example?: unknown }> } }>> })?.paths ?? {}
	return Object.entries(paths).flatMap(([path, methods]) => Object.entries(methods ?? {}).filter(([m]) => METHODS.includes(m)).map(([method, op]) => {
		const json = op.requestBody?.content?.['application/json']
		return { method: method.toUpperCase(), path, summary: op.summary, ...(json ? { body: json.example ?? sample(json.schema, api) } : {}) }
	}))
}

/** The part of a URL its API's paths go after: its docs' folder */
export const join = (base: string, path: string) => /^https?:\/\//i.test(path) ? path : new URL(base).origin + (path.startsWith('/') ? path : `/${path}`)

export interface McpItem { name: string, title?: string, description?: string, uri?: string, inputSchema?: Schema, arguments?: { name: string, required?: boolean }[] }

/** A client of an MCP server by Streamable HTTP: `ask` is a fetch to its URL, with the credential */
export class Mcp {
	private id = 0
	private session?: string
	private version?: string
	private ask: (init: RequestInit) => Promise<Response>
	constructor (ask: (init: RequestInit) => Promise<Response>) { this.ask = ask }

	private post (message: object) {
		return this.ask({
			method: 'POST',
			headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream', ...(this.session ? { 'Mcp-Session-Id': this.session } : {}), ...(this.version ? { 'MCP-Protocol-Version': this.version } : {}) },
			body: JSON.stringify({ jsonrpc: '2.0', ...message })
		})
	}

	async request<T = Record<string, unknown>> (method: string, params: object = {}): Promise<T> {
		const id = ++this.id
		const response = await this.post({ id, method, params })
		this.session ??= response.headers.get('mcp-session-id') ?? undefined
		type Answer = { id?: number, result?: T, error?: { message: string } }
		let answer: Answer | undefined
		if (response.ok && response.body && response.headers.get('content-type')?.includes('text/event-stream')) {
			for await (const event of eventsOf(response.body)) {
				const message = JSON.parse(event.data) as Answer
				if (message.id === id) { answer = message; break }
			}
		} else {
			const text = await response.text()
			try { answer = JSON.parse(text) } catch { throw new Error(`${response.status} ${response.statusText} ${text.slice(0, 200)}`) }
			if (!response.ok && !answer?.error?.message) throw new Error(`${response.status} ${(answer as { message?: string })?.message ?? response.statusText}`)
		}
		if (answer?.error) throw new Error(answer.error.message ?? String(answer.error))
		return answer?.result as T
	}

	/** Says hello, and what the server has */
	async open () {
		const hello = await this.request<{ protocolVersion: string, capabilities?: Record<string, unknown>, serverInfo?: { name: string, version: string }, instructions?: string }>('initialize',
			{ protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'oversight-ide', version: '1' } })
		this.version = hello.protocolVersion
		await this.post({ method: 'notifications/initialized' })
		const list = async (what: 'tools' | 'resources' | 'prompts') => {
			const all: McpItem[] = []
			if (!hello.capabilities?.[what]) return all
			let cursor: string | undefined
			do {
				const page = await this.request<Record<string, unknown>>(`${what}/list`, cursor ? { cursor } : {})
				all.push(...page[what] as McpItem[])
				cursor = page.nextCursor as string | undefined
			} while (cursor && all.length < 1000)
			return all
		}
		const [tools, resources, prompts] = [await list('tools'), await list('resources'), await list('prompts')]
		return { hello, tools, resources, prompts }
	}
}
