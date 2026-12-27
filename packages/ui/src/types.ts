/** What `GET /v1/status` answers (docs/OVERSIGHT.md §5.2, §6.7). Only what the elements read is typed. */

/** A text of the configuration: plain, or one per language (`{ en: …, es: … }`) */
export type Text = string | Record<string, string>

export type State = 'running' | 'starting' | 'stopped' | 'blocked' | 'degraded' | 'missing' | 'unknown'

export interface Dependency {
	id: string
	required: boolean
	state: State
}

export interface NetworkAddress {
	name: string
	zone?: string | null
	address?: string | null
}

export interface Instance {
	/** Of which source it is (oversight 0.8.0) */
	source?: string
	id: string
	name: string
	state: string
	health?: string | null
	restarts: number
	host?: string | null
	networks: NetworkAddress[]
}

export interface Port {
	port: number
	name?: string
	protocol?: string
}

/** Where a service answers, as the backend of the IDE reaches it */
export interface Endpoint {
	name: string
	url: string
	audience?: string | null
	/** http, sse, websocket or mcp: with what it is opened */
	protocol?: string
	/** Its OpenAPI: a URL, or a path of it */
	docs?: string
}

export interface LogLine {
	instance: string
	stream: 'stdout' | 'stderr' | string
	time?: string | null
	text: string
}

/** What a role may see of a service, besides that it is there and its state */
export type Aspect = 'logs' | 'metrics' | 'traces' | 'alerts' | 'resources'

export interface ServiceStatus {
	id: string
	name: string
	description?: Text | null
	site: string
	layer?: string | null
	/** What it is called (oversight 0.8.0) */
	layerName?: Text | null
	group?: string | null
	criticality?: string | null
	tags: string[]
	attributes?: Record<string, unknown>
	instances?: Instance[]
	ports?: Port[]
	endpoints?: Endpoint[]
	links?: Record<string, string>
	/** Where it comes from and what it speaks (oversight 0.8.0): only what the scenario says */
	repositoryUrl?: string
	siteUrl?: string
	wikiUrl?: string
	license?: { name: string, url?: string }
	protocols?: string[]
	/** The volumes it uses, and the networks of the scenario it belongs to (oversight 0.8.0) */
	volumes?: { name: string, path?: string, readOnly: boolean, mapped?: VolumeTarget }[]
	networks?: string[]
	platform?: { name: string, adapter: string } | null
	supervised: boolean
	/** False: no source of the stage has it, and that isn't a fault (oversight 0.8.0) */
	inStage?: boolean
	/** Where it runs, each with what is seen there (oversight 0.8.0) */
	sources?: { name: string, adapter: string, workload: string, state: State }[]
	optional: boolean
	protected: boolean
	workload: {
		name: string
		state: State
		replicas: { current: number, ready: number, min?: number, max?: number }
		health?: string | null
		kind?: string | null
	}
	dependencies: Dependency[]
	capabilities: string[]
	unavailable: Record<string, string>
	stoppedOnPurpose: boolean
	/** What who asks sees of it, by its roles; without it, everything (oversight before 0.11) */
	sees?: Aspect[]
}

export interface Status {
	site: string
	/** Always empty since oversight 0.8.0 */
	stages?: string[]
	state: State
	services: ServiceStatus[]
	undeclared: { platform: string, workload: string, kind: string }[]
	platformErrors: Record<string, string>
}

/** What one running instance uses now (`GET /v1/services/{id}/stats`, the platform's stats). */
export interface InstanceStats {
	instance: string
	host?: string | null
	/** Of one CPU: 250 = two and a half */
	cpuPercent?: number | null
	memoryBytes?: number | null
	memoryLimitBytes?: number | null
	networkRxBytes?: number | null
	networkTxBytes?: number | null
	blockReadBytes?: number | null
	blockWriteBytes?: number | null
	pids?: number | null
}

/** `GET /v1/stats`: every service's instances, and why some couldn't be read */
export interface AllStats {
	services: Record<string, InstanceStats[]>
	errors: Record<string, string>
}

/** A host (docker) or a node (kubernetes), `GET /v1/hosts` */
export interface Host {
	name: string
	os?: string | null
	kernel?: string | null
	architecture?: string | null
	cpus?: number | null
	memoryBytes?: number | null
	runtime?: string | null
	state: string
	conditions?: string[]
	cordoned?: boolean
	labels?: Record<string, string>
}

export interface Hosts {
	hosts: { platform: string, host: Host }[]
	platformErrors: Record<string, string>
}

/** The telemetry sources of an `oversight ops` (`GET /v1/telemetry`) */
export interface TelemetrySources {
	logs: string[]
	metrics: Record<string, string[]>
	/** The hosts' presets of the default metrics source */
	hostPresets?: string[]
	defaultLogs?: string | null
	defaultMetrics?: string | null
	traces?: string[]
	defaultTraces?: string | null
	/** oversight-ops 0.9.0 */
	alerts?: string[]
}

export type Signal = 'metrics' | 'logs' | 'traces'

/** Where a tool shows a signal of a service, or a trace (oversight-ops 0.10.0) */
export interface ToolLink {
	signal: Signal
	/** What it is called: Grafana, Kibana… */
	tool: string
	url: string
}

/** An alert that fires now (GET /v1/alerts of oversight-ops 0.9.0) */
export interface Alert {
	id: string
	name: string
	level: 'critical' | 'warning' | 'info'
	/** As its tool calls it */
	severity?: string | null
	silenced: boolean
	/** RFC 3339 */
	since: string
	summary?: string | null
	url?: string | null
	/** The tool it comes from */
	source: string
	/** The service of the domain it is of, if it is known */
	serviceId?: string | null
	host?: string | null
	labels: Record<string, string>
}

export interface Alerts {
	alerts: Alert[]
	/** The tools that couldn't be read, and why */
	errors: Record<string, string>
}

/** One trace of a search (GET /v1/services/{id}/traces of oversight-ops) */
export interface TraceSummary {
	traceId: string
	rootService: string
	rootName: string
	/** Unix ms */
	startMs: number
	durationMs: number
	spans: number
	errors: number
	/** Who calls whom in it, of a search of several services */
	calls?: Call[]
}

/** One end of a call: a service of the domain (`id`), or what the trace calls it; without a name, nobody known */
export interface Party {
	id?: string | null
	name?: string | null
}

/** The calls of one to another (oversight-ops 0.8.0) */
export interface Call {
	from: Party
	to: Party
	count: number
	errors: number
	totalMs: number
	maxMs: number
}

/** The traces some services took part in (GET /v1/traces of oversight-ops 0.8.0) */
export interface Traces {
	traces: TraceSummary[]
	/** The calls of all of them, together */
	calls: Call[]
	errors: Record<string, string>
}

/** One span of a trace */
export interface Span {
	spanId: string
	parentId?: string | null
	service: string
	name: string
	kind: string
	startMs: number
	durationMs: number
	error: boolean
	statusMessage?: string | null
	attributes: Record<string, string>
	/** The service of the domain it is of (oversight-ops 0.8.0) */
	serviceId?: string | null
	/** What it calls, if that one has no span of its own */
	to?: Party | null
}

/** A whole trace (GET /v1/traces/{id}) */
export interface Trace {
	traceId: string
	spans: Span[]
	/** Who calls whom in it (oversight-ops 0.8.0) */
	calls?: Call[]
}

/** One entry of a telemetry backend's logs */
export interface TelemetryLog {
	time: string
	severity?: string | null
	traceId?: string | null
	text: string
	labels: Record<string, string>
}

/** One series of a metric: its labels and its points ([unix seconds, value]) */
export interface Series {
	labels: Record<string, string>
	points: [number, number][]
}

/** A view the scenario defines (`GET /v1/views`): which services are seen, in which layers, and how they are drawn */
export interface View {
	name: string
	title: Text
	description?: Text
	/** The one shown at first */
	default: boolean
	/** Who looks at it, each one seeing only some of its services (oversight 0.10.0) */
	roles?: ViewRole[]
}

export interface ViewRole {
	name: string
	title: Text
	description?: Text
}

export interface Whoami {
	permissions: string[]
	/** Only of a credential that sees a part: the roles (`view.role`) it sees it by (oversight 0.10.0) */
	roles?: string[]
}

/** What the scenario defines besides its services and views (`GET /v1/definition`, oversight 0.8.0) */
export interface Definition {
	site: string
	/** The stage it is told of, and every one there is */
	stage?: string
	stages?: { name: string, title: Text, description?: Text, sources: string[], default: boolean }[]
	/** Where the services of the stage run */
	sources?: SourceInfo[]
	observability: SignalInfo[]
	networks: NetworkInfo[]
	volumes: VolumeInfo[]
}

/** A network: `network` is what the platform calls it */
export interface NetworkInfo { name: string, title: Text, description?: Text, network: string, services: string[] }

/** Where some services keep their data; `mapped`: what it is on the platform */
export interface VolumeInfo { name: string, title: Text, description?: Text, mapped?: VolumeTarget, services: string[] }

export interface VolumeTarget { type?: string, source: string }

/** Where services run; `adapter`: none, of one that isn't configured yet; `services`: the ones its mapping says, by id */
export interface SourceInfo { name: string, title: Text, adapter: string | null, services: string[] | null }

/** An environment (`GET /v1/stages`): with some of the sources */
export interface StageInfo {
	name: string
	title: Text
	description?: Text
	sources: string[]
	default: boolean
	/** Why it couldn't be loaded */
	error: string | null
}

/** Where services run, with its settings: any text may have `${NAME}` or `${NAME:default}` */
export interface Source {
	/** docker, kubernetes or host */
	adapter: string
	title?: Text
	/** Which services it has: the name of a mapping, or each one with what the source calls it */
	mapping?: string | { services: Record<string, string | null> | string[] }
	[setting: string]: unknown
}

/** `GET /v1/config/sources/{name}` */
export interface SourceConfig {
	name: string
	/** As it is written; null, if there is none yet */
	source: Source | null
	/** The file it is saved in, if it has its own */
	file: string | null
	editable: boolean
	/** Why it isn't */
	why: string | null
	/** The stages that have it */
	stages: string[]
	/** The mappings it may name */
	mappings: Record<string, Record<string, string | null>>
}

/** `POST /v1/config/sources/{name}/test` */
export interface SourceTest {
	ok: boolean
	error: string | null
	version: string | null
	hosts: string[]
	workloads: string[]
	/** How many services it should have, and which ones it doesn't */
	services: number
	missing: string[]
	/** What it doesn't let read */
	notes: string[]
}

/** Where a signal is read from: `logs`, `metrics`, `traces`, `errors`, `alerts`, or `ui` (where the links go) */
export interface SignalInfo {
	signal: 'logs' | 'metrics' | 'traces' | 'errors' | 'alerts' | 'ui'
	name: string
	adapter: string
	/** Only to who may read the telemetry */
	url?: string
}

/** What the graph draws (`GET /v1/topology`) */
export interface Topology {
	site: string
	layers: { id: string, name: Text, order: number, description?: Text }[]
	nodes: TopologyNode[]
	relations: TopologyRelation[]
}

export interface TopologyNode {
	id: string
	/** service, hardware, device, host, external */
	kind: string
	name: string
	site: string
	layer?: string | null
	group?: string | null
	icon?: string | null
	criticality?: string | null
	supervised: boolean
	/** False: no source of this stage has it (oversight 0.8.0) */
	inStage?: boolean
	derivesFrom?: string | null
}

export interface TopologyRelation {
	from: string
	to: string
	label?: string | null
	kind: 'calls' | 'reads' | 'writes' | 'publishes'
	required: boolean
}

/** A view's layout of the graph, as oversight keeps it: in the view's file, or in layout.yaml (`/v1/layouts/{view}`) */
export interface TopologyLayout {
	/** Where each layer goes: a grid of 12 columns (x, w) and as many rows as needed (y, h; without h, what its services
	 * need), its services side by side (horizontal) or one under another (vertical). The key of the nodes without a layer is '' */
	grid?: Record<string, { x: number, y: number, w: number, h?: number, direction: 'horizontal' | 'vertical' }>
	/** Without a grid, where the layers go: right (columns, default) or down (rows) */
	direction?: 'right' | 'down'
	/** The layers' order, if not the catalog's */
	layers?: string[]
	/** Nodes not drawn */
	hidden?: string[]
	/** Each node's place, if not the automatic one: [x, y] from the corner of its layer (without a grid, of the drawing) */
	nodes?: Record<string, [number, number]>
	/** A link's bends, `from>to` */
	links?: Record<string, { vertices: [number, number][] }>
}

/** `GET /v1/config/definition`: the things of the YAML of the definition, by section */
export interface Things {
	files: { file: string, editable: boolean, why: string | null }[]
	sections: Record<string, { name: string, files: string[] }[]>
}

/** What one file says of a thing */
export interface ThingPart {
	file: string
	/** A file of its own */
	own: boolean
	editable: boolean
	/** Why it isn't */
	why: string | null
	value: Record<string, unknown> | string
	yaml: string
	/** What the file had: sent back, so that nobody's change is lost */
	revision: string
}

export interface Thing { section: string, name: string, parts: ThingPart[] }

/** All that a file says of it, as a value or as YAML */
export type ThingChange = ({ value: unknown } | { yaml: string }) & { file?: string, revision?: string }

export interface KnownCategory { name: string, title: Text }

/** A service people commonly run, as its official image is by default */
export interface KnownService {
	name: string
	title: string
	category: string
	description: Text
	license: { name: string, url?: string }
	siteUrl?: string
	repositoryUrl?: string
	tags: string[]
	protocols: string[]
	ports: Record<string, { name?: string | null, protocol?: string | null }>
	/** Where it keeps its data */
	data?: string
	/** Its logo, an SVG */
	icon?: string
}

export interface KnownPage { total: number, categories: KnownCategory[], services: KnownService[] }
