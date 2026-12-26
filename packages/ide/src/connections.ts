// The connections of the IDE: kept in this browser (localStorage), never in the backend. A token is kept only for the tab
// (sessionStorage) unless asked to be remembered.
export interface Connection {
	id: string
	name: string
	url: string
	/** Its oversight-ops (logs and metrics), as the backend reaches it */
	opsUrl?: string
	/** The stage it works with; none, the default one */
	stage?: string
	remember: boolean
}

const KEY = 'oversight-ide.connections'
const TOKENS = 'oversight-ide.tokens'

const read = (storage: Storage, key: string) => { try { return JSON.parse(storage.getItem(key) ?? '') } catch { return undefined } }

export const loadConnections = (): Connection[] => {
	const list = read(localStorage, KEY)
	return Array.isArray(list) ? list.filter(c => c && typeof c.url === 'string') : []
}

export const saveConnections = (list: Connection[]) => localStorage.setItem(KEY, JSON.stringify(list))

const tokens = (storage: Storage): Record<string, string> => read(storage, TOKENS) ?? {}

export const tokenOf = (c: Connection): string | undefined => tokens(sessionStorage)[c.id] ?? tokens(localStorage)[c.id]

export const setToken = (c: Connection, token: string) => {
	for (const storage of [sessionStorage, localStorage]) {
		const all = tokens(storage)
		delete all[c.id]
		if (token && (storage === localStorage) === c.remember) all[c.id] = token
		storage.setItem(TOKENS, JSON.stringify(all))
	}
}

export const forget = (c: Connection) => setToken({ ...c, remember: false }, '')
