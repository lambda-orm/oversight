// The clients of the oversight APIs the elements use (docs/OVERSIGHT.md §11.1): the daemon's (`oversight serve`: state,
// control, the platform's logs and stats, hosts) and the telemetry's (`oversight ops serve`: logs and metrics from the
// scenario's backends). The portal gives each base URL (behind its gateway) and, if the API asks for one, how to get the
// credential.
import type { Alerts, AllStats, Definition, Hosts, InstanceStats, KnownPage, KnownService, LogLine, Series, ServiceStatus, Source, SourceConfig, SourceTest, StageInfo, Status, TelemetryLog, TelemetrySources, Thing, ThingChange, Things, ToolLink, Topology, Trace, Traces, TraceSummary, TopologyLayout, View, Whoami } from './types.ts'

export type TokenSource = () => string | undefined | null | Promise<string | undefined | null>

export type Action = 'start' | 'stop' | 'restart'

export class OversightError extends Error {
	readonly status?: number
	constructor (message: string, status?: number) {
		super(message)
		this.status = status
	}
}

/** A node's id (`<site>/<name>`) as one segment of a path */
export const segment = (id: string): string => encodeURIComponent(id)

/** A query string of the values given (undefined and empty are left out) */
export const query = (values: Record<string, string | number | undefined | null>): string => {
	const parts = Object.entries(values).filter(([, v]) => v !== undefined && v !== null && v !== '')
		.map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(String(v))}`)
	return parts.length ? `?${parts.join('&')}` : ''
}

/** What the elements take as their `view`: a view, or a view as one of its roles sees it (`sales/seller`: a name has no `/`) */
export const lookOf = (look?: string): { view?: string, role?: string } => {
	const [view, role] = (look ?? '').split('/')
	return { view: view || undefined, role: role || undefined }
}

const caller = (api: string, getToken?: TokenSource) => {
	const base = api.replace(/\/+$/, '')
	const call = async <T>(method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, signal?: AbortSignal, body?: unknown): Promise<T> => {
		const token = getToken ? await getToken() : undefined
		let response: Response
		try {
			response = await fetch(`${base}${path}`, {
				method,
				headers: { Accept: 'application/json', ...(body !== undefined ? { 'Content-Type': 'application/json' } : {}), ...(token ? { Authorization: `Bearer ${token}` } : {}) },
				body: body !== undefined ? JSON.stringify(body) : undefined,
				signal
			})
		} catch (e) {
			if ((e as Error).name === 'AbortError') throw e
			throw new OversightError((e as Error).message)
		}
		if (!response.ok) {
			let message = `${response.status} ${response.statusText}`
			try { const body = await response.json(); message = body.message ?? body.error ?? message } catch { /* not JSON */ }
			throw new OversightError(message, response.status)
		}
		return response.json() as Promise<T>
	}
	return call
}

export const createClient = (api: string, getToken?: TokenSource) => {
	const call = caller(api, getToken)
	return {
		/** Of everything, or only what a view shows (by its layers); `view/role`, only what that role of it sees (oversight 0.10.0) */
		status: (signal?: AbortSignal, view?: string) => call<Status>('GET', `/v1/status${query(lookOf(view))}`, signal),
		/** `view/role`: what that role sees of it, in `sees` (oversight 0.11.0) */
		service: (id: string, signal?: AbortSignal, view?: string) => call<ServiceStatus>('GET', `/v1/services/${segment(id)}${query(lookOf(view))}`, signal),
		logs: (id: string, tail = 200, signal?: AbortSignal) =>
			call<{ lines: LogLine[] }>('GET', `/v1/services/${segment(id)}/logs?tail=${tail}`, signal).then(r => r.lines),
		act: (id: string, action: Action) => call<{ ok: boolean }>('POST', `/v1/services/${segment(id)}/${action}`),
		stats: (id: string, signal?: AbortSignal) =>
			call<{ instances: InstanceStats[] }>('GET', `/v1/services/${segment(id)}/stats`, signal).then(r => r.instances),
		allStats: (signal?: AbortSignal, view?: string) => call<AllStats>('GET', `/v1/stats${query(lookOf(view))}`, signal),
		hosts: (signal?: AbortSignal) => call<Hosts>('GET', '/v1/hosts', signal),
		topology: (signal?: AbortSignal, view?: string) => call<Topology>('GET', `/v1/topology${query(lookOf(view))}`, signal),
		/** The views the scenario defines; none, of an oversight without them (before 0.8) */
		views: (signal?: AbortSignal) => call<{ views: View[] }>('GET', '/v1/views', signal).then(r => r.views, (e: OversightError) => {
			if (e.status === 404) return [] as View[]
			throw e
		}),
		/** The stage, its sources, where each signal is, the networks and the volumes; undefined, of an oversight that doesn't tell them (before 0.8) */
		definition: (signal?: AbortSignal) => call<Definition>('GET', '/v1/definition', signal).then(d => d as Definition | undefined, (e: OversightError) => {
			if (e.status === 404) return undefined
			throw e
		}),
		/** The stages this credential may read; undefined, of an oversight without them (before 0.8). Another one is asked with `/stages/{name}` after the address */
		stages: (signal?: AbortSignal) => call<{ stages: StageInfo[] }>('GET', '/v1/stages', signal).then(r => r.stages as StageInfo[] | undefined, (e: OversightError) => {
			if (e.status === 404) return undefined
			throw e
		}),
		/** A source as written: needs `admin` in every stage (oversight 0.8.0) */
		source: (name: string, signal?: AbortSignal) => call<SourceConfig>('GET', `/v1/config/sources/${segment(name)}`, signal),
		/** Tries a source, saved or not */
		testSource: (name: string, source: Source) => call<SourceTest>('POST', `/v1/config/sources/${segment(name)}/test`, undefined, source),
		/** Saves it, and oversight supervises with it at once */
		saveSource: (name: string, source: Source) => call<{ ok: boolean }>('PUT', `/v1/config/sources/${segment(name)}`, undefined, source),
		/** What the YAML of the definition has, by section, and in which files: needs `admin` in every stage (oversight 0.10.0) */
		things: (signal?: AbortSignal) => call<Things>('GET', '/v1/config/definition', signal),
		/** What is written of one thing of it, in each file */
		thing: (section: string, name: string, signal?: AbortSignal) => call<Thing>('GET', `/v1/config/definition/${segment(section)}/${segment(name)}`, signal),
		/** Writes it, there or new, and oversight supervises with it at once */
		saveThing: (section: string, name: string, change: ThingChange) => call<{ ok: boolean, file: string, warnings: string[] }>('PUT', `/v1/config/definition/${segment(section)}/${segment(name)}`, undefined, change),
		/** Takes it out: of a file or, without it, of every one */
		deleteThing: (section: string, name: string, file?: string) => call<{ ok: boolean, warnings: string[] }>('DELETE', `/v1/config/definition/${segment(section)}/${segment(name)}${query({ file })}`),
		/** From a value to its YAML, or back: nothing is saved */
		toYaml: (from: { yaml: string } | { value: unknown }) => call<{ yaml: string, value: Record<string, unknown> | string | null }>('POST', '/v1/config/yaml', undefined, from),
		/** A page of the services people commonly run (oversight 0.10.0) */
		knownServices: (options: { q?: string, category?: string, offset?: number, limit?: number } = {}, signal?: AbortSignal) => call<KnownPage>('GET', `/v1/known-services${query(options)}`, signal),
		/** One of them, and what is written for it in the definition for a service called `as` */
		knownService: (name: string, as?: string, signal?: AbortSignal) => call<{ service: KnownService, definition: Record<string, unknown> }>('GET', `/v1/known-services/${segment(name)}${query({ as })}`, signal),
		/** A view's saved layout of the graph (null: none, laid out automatically) */
		layout: (view: string, signal?: AbortSignal) =>
			call<{ layout: TopologyLayout | null }>('GET', `/v1/layouts/${encodeURIComponent(view)}`, signal).then(r => r.layout),
		saveLayout: (view: string, layout: TopologyLayout) => call<{ ok: boolean }>('PUT', `/v1/layouts/${encodeURIComponent(view)}`, undefined, layout),
		deleteLayout: (view: string) => call<{ ok: boolean }>('DELETE', `/v1/layouts/${encodeURIComponent(view)}`),
		whoami: (signal?: AbortSignal) => call<Whoami>('GET', '/v1/whoami', signal),
		live: (signal?: AbortSignal) => call<{ status: string }>('GET', '/health/live', signal)
	}
}

export interface LogOptions {
	/** Seconds back from now */
	since?: number
	limit?: number
	/** Lines that contain this text */
	contains?: string
}

export interface TraceOptions {
	/** Seconds back from now */
	since?: number
	limit?: number
	/** Only the ones with an error */
	errors?: boolean
	minDurationMs?: number
	/** With a span whose name has this text */
	operation?: string
	/** The health checks too */
	health?: boolean
}

const traceQuery = (o: TraceOptions) =>
	({ since: o.since, limit: o.limit, errors: o.errors ? 'true' : undefined, minDurationMs: o.minDurationMs, operation: o.operation, health: o.health === false ? 'false' : undefined })

/** The client of `oversight ops serve`: the services' telemetry */
export const createOpsClient = (api: string, getToken?: TokenSource) => {
	const call = caller(api, getToken)
	return {
		sources: (signal?: AbortSignal) => call<TelemetrySources>('GET', '/v1/telemetry', signal),
		/** Whether a source answers (oversight 0.8.0) */
		test: (signal: 'logs' | 'metrics' | 'traces' | 'alerts', name: string) => call<{ ok: boolean, error?: string | null, found: number, ms: number }>('GET', `/v1/telemetry/${signal}/${segment(name)}/test`),
		logs: (id: string, options: LogOptions = {}, signal?: AbortSignal) =>
			call<{ lines: TelemetryLog[] }>('GET', `/v1/services/${segment(id)}/logs${query({ since: options.since, limit: options.limit, contains: options.contains })}`, signal).then(r => r.lines),
		/** A service's latest traces, newest first */
		traces: (id: string, options: TraceOptions = {}, signal?: AbortSignal) =>
			call<{ traces: TraceSummary[] }>('GET', `/v1/services/${segment(id)}/traces${query(traceQuery(options))}`, signal).then(r => r.traces),
		/** The latest traces any of these services took part in, with who calls whom; `between`: only the ones that go from one to another (oversight 0.8.0) */
		tracesOf: (ids: string[], options: TraceOptions & { between?: boolean } = {}, signal?: AbortSignal) =>
			call<Traces>('GET', `/v1/traces${query({ services: ids.join(','), ...traceQuery(options), between: options.between ? 'true' : undefined })}`, signal),
		/** The alerts that fire now: of these services or, without them, all, also the ones of none (oversight 0.9.0) */
		alerts: (ids?: string[], signal?: AbortSignal) => call<Alerts>('GET', `/v1/alerts${query({ services: ids?.join(',') })}`, signal),
		/** Where the tools show this service (Grafana, Kibana…), over the last `since` seconds (oversight 0.10.0) */
		links: (id: string, since?: number, signal?: AbortSignal) =>
			call<{ links: ToolLink[] }>('GET', `/v1/services/${segment(id)}/links${query({ since })}`, signal).then(r => r.links),
		/** Where the tools show a trace (oversight 0.10.0) */
		traceLinks: (traceId: string, signal?: AbortSignal) =>
			call<{ links: ToolLink[] }>('GET', `/v1/traces/${segment(traceId)}/links`, signal).then(r => r.links),
		/** One trace, whole */
		trace: (traceId: string, signal?: AbortSignal) => call<Trace>('GET', `/v1/traces/${segment(traceId)}`, signal),
		presets: (id: string, signal?: AbortSignal) =>
			call<{ presets: string[] }>('GET', `/v1/services/${segment(id)}/metrics`, signal).then(r => r.presets),
		metric: (id: string, preset: string, range = 3600, signal?: AbortSignal) =>
			call<{ series: Series[] }>('GET', `/v1/services/${segment(id)}/metrics/${encodeURIComponent(preset)}${query({ range })}`, signal).then(r => r.series),
		/** One preset of several services, to compare them: each series labelled `service`; `errors`: who couldn't answer */
		compare: (ids: string[], preset: string, range = 3600, signal?: AbortSignal) =>
			call<{ series: Series[], errors: Record<string, string> }>('GET', `/v1/metrics/${encodeURIComponent(preset)}${query({ services: ids.join(','), range })}`, signal),
		hostMetric: (host: string, preset: string, range = 3600, signal?: AbortSignal) =>
			call<{ series: Series[] }>('GET', `/v1/hosts/${encodeURIComponent(host)}/metrics/${encodeURIComponent(preset)}${query({ range })}`, signal).then(r => r.series),
		whoami: (signal?: AbortSignal) => call<Whoami>('GET', '/v1/whoami', signal)
	}
}
