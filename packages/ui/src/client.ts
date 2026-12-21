// The client of the oversight API the elements use (docs/OVERSIGHT.md §11.1). The portal gives the base URL (behind
// its gateway) and, if the API asks for one, how to get the credential.
import type { Status } from './types.ts'

export type TokenSource = () => string | undefined | null | Promise<string | undefined | null>

export class OversightError extends Error {
	constructor (message: string, readonly status?: number) { super(message) }
}

export const createClient = (api: string, getToken?: TokenSource) => {
	const base = api.replace(/\/+$/, '')
	const get = async <T>(path: string, signal?: AbortSignal): Promise<T> => {
		const token = getToken ? await getToken() : undefined
		let response: Response
		try {
			response = await fetch(`${base}${path}`, { headers: { Accept: 'application/json', ...(token ? { Authorization: `Bearer ${token}` } : {}) }, signal })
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
		status: (signal?: AbortSignal) => get<Status>('/v1/status', signal),
		live: (signal?: AbortSignal) => get<{ status: string }>('/health/live', signal)
	}
}
