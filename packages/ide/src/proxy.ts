/**
 * The browser talks only to the backend of the IDE (its own origin: the daemons answer no CORS). A daemon's URL, as the
 * backend reaches it, goes in the path: {IDE}/ov/{base64url of the URL}/{rest of the path} (server/server.mjs).
 */
export const base64url = (text: string) => btoa(unescape(encodeURIComponent(text))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')

/** The base URL of a daemon through the backend: the desktop app gives the base of its local proxy, the web image the page */
export const viaProxy = (target: string, pageBase: string = document.baseURI): string => {
	const url = new URL(target.trim())
	if (url.protocol !== 'http:' && url.protocol !== 'https:') throw new Error('the URL of an oversight is http or https')
	const http = `${url.protocol}//${url.host}${url.pathname.replace(/\/+$/, '')}`
	const base = (globalThis as { oversightDesktop?: { proxyBase?: string } }).oversightDesktop?.proxyBase ?? pageBase
	return new URL(`ov/${base64url(http)}`, base).toString()
}

/** The API of a stage of a daemon: of the default one, its own */
export const ofStage = (api: string, stage?: string): string => stage ? `${api}/stages/${encodeURIComponent(stage)}` : api
