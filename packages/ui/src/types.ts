/** What `GET /v1/status` answers (docs/OVERSIGHT.md §5.2, §6.7). Only what the elements read is typed. */

/** A text of the configuration: plain, or one per language (`{ en: …, es: … }`) */
export type Text = string | Record<string, string>

export type State = 'running' | 'starting' | 'stopped' | 'blocked' | 'degraded' | 'missing' | 'unknown'

export interface Dependency {
	id: string
	required: boolean
	state: State
}

export interface ServiceStatus {
	id: string
	name: string
	description?: Text | null
	site: string
	layer?: string | null
	group?: string | null
	criticality?: string | null
	tags: string[]
	supervised: boolean
	optional: boolean
	protected: boolean
	workload: {
		name: string
		state: State
		replicas: { current: number, ready: number, min?: number, max?: number }
		health?: string | null
	}
	dependencies: Dependency[]
	capabilities: string[]
	unavailable: Record<string, string>
	stoppedOnPurpose: boolean
}

export interface Status {
	site: string
	stages: string[]
	state: State
	services: ServiceStatus[]
	undeclared: { platform: string, workload: string, kind: string }[]
	platformErrors: Record<string, string>
}
