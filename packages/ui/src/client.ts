// The client of the oversight API the elements use (docs/OVERSIGHT.md §11.1). The portal gives the base URL (behind
// its gateway) and, if the API asks for one, how to get the credential.
import type { LogLine, ServiceStatus, Status } from './types.ts'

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

export const createClient = (api: string, getToken?: TokenSource) => {
	const base = api.replace(/\/+$/, '')
	const call = async <T>(method: 'GET' | 'POST', path: string, signal?: AbortSignal): Promise<T> => {
		const token = getToken ? await getToken() : undefined
		let response: Response
		try {
			response = await fetch(`${base}${path}`, { method, headers: { Accept: 'application/json', ...(token ? { Authorization: `Bearer ${token}` } : {}) }, signal })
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
	return {
		status: (signal?: AbortSignal) => call<Status>('GET', '/v1/status', signal),
		service: (id: string, signal?: AbortSignal) => call<ServiceStatus>('GET', `/v1/services/${segment(id)}`, signal),
		logs: (id: string, tail = 200, signal?: AbortSignal) =>
			call<{ lines: LogLine[] }>('GET', `/v1/services/${segment(id)}/logs?tail=${tail}`, signal).then(r => r.lines),
		act: (id: string, action: Action) => call<{ ok: boolean }>('POST', `/v1/services/${segment(id)}/${action}`),
		whoami: (signal?: AbortSignal) => call<{ permissions: string[] }>('GET', '/v1/whoami', signal),
		live: (signal?: AbortSignal) => call<{ status: string }>('GET', '/health/live', signal)
	}
}
