// The oversight IDE: a list of connections (each an oversight daemon and, optionally, its oversight-ops, through the
// backend's proxy) and the one picked drawn by <ov-services> of @lambdaorm/oversight-ui: services, current use, history and hosts, a
// service's detail with its actions and, with the telemetry, its logs and metrics.
import '@lambdaorm/oversight-ui'
import type { OvServices } from '@lambdaorm/oversight-ui'
import './app.css'
import { type Connection, forget, loadConnections, saveConnections, setToken, tokenOf } from './connections.ts'
import { viaProxy } from './proxy.ts'
import { type Lang, t } from './texts.ts'

const prefs = { lang: (localStorage.getItem('oversight-ide.lang') as Lang) ?? (navigator.language.startsWith('es') ? 'es' : 'en'), theme: localStorage.getItem('oversight-ide.theme') ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') }
let connections = loadConnections()
let current = connections[0]?.id

const root = document.getElementById('root')!
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...children: (Node | string | null | undefined)[]) => {
	const node = document.createElement(tag)
	for (const [k, v] of Object.entries(props)) {
		if (k.startsWith('on') && typeof v === 'function') node.addEventListener(k.slice(2).toLowerCase(), v as EventListener)
		else if (k === 'class') node.className = String(v)
		else (node as unknown as Record<string, unknown>)[k] = v
	}
	for (const c of children) if (c != null) node.append(c)
	return node
}

const render = () => {
	document.documentElement.dataset.theme = prefs.theme
	document.documentElement.lang = prefs.lang
	const L = prefs.lang
	const list = el('div', { class: 'list' }, ...connections.map(c => el('div', { class: `item${c.id === current ? ' on' : ''}`, onclick: () => { current = c.id; render() } },
		el('div', {}, c.name, el('small', {}, c.url)),
		el('button', { class: 'x', title: t(L, 'remove'), onclick: (e: Event) => { e.stopPropagation(); forget(c); connections = connections.filter(x => x.id !== c.id); saveConnections(connections); if (current === c.id) current = connections[0]?.id; render() } }, '×'))))
	const name = el('input', { placeholder: t(L, 'name'), required: true })
	const url = el('input', { placeholder: t(L, 'url'), required: true, type: 'url' })
	const ops = el('input', { placeholder: t(L, 'opsUrl'), type: 'url' })
	const token = el('input', { placeholder: t(L, 'token'), type: 'password', autocomplete: 'off' })
	const remember = el('input', { type: 'checkbox' })
	const form = el('form', { onsubmit: (e: Event) => {
		e.preventDefault()
		try { viaProxy(url.value) } catch { url.setCustomValidity(t(L, 'badUrl')); url.reportValidity(); return }
		if (ops.value.trim()) try { viaProxy(ops.value) } catch { ops.setCustomValidity(t(L, 'badUrl')); ops.reportValidity(); return }
		const c: Connection = { id: crypto.randomUUID(), name: name.value.trim(), url: url.value.trim(), opsUrl: ops.value.trim() || undefined, remember: remember.checked }
		connections = [...connections, c]
		saveConnections(connections)
		setToken(c, token.value)
		current = c.id
		render()
	} }, el('strong', {}, t(L, 'add')), name, url, ops, token, el('label', { class: 'check' }, remember, t(L, 'remember')), el('button', { class: 'primary', type: 'submit' }, t(L, 'add')))
	const lang = el('select', { onchange: (e: Event) => { prefs.lang = (e.target as HTMLSelectElement).value as Lang; localStorage.setItem('oversight-ide.lang', prefs.lang); render() } },
		...(['en', 'es'] as Lang[]).map(l => el('option', { value: l, selected: l === L }, l === 'en' ? 'English' : 'Español')))
	const theme = el('select', { title: t(L, 'theme'), onchange: (e: Event) => { prefs.theme = (e.target as HTMLSelectElement).value; localStorage.setItem('oversight-ide.theme', prefs.theme); render() } },
		...['light', 'dark'].map(v => el('option', { value: v, selected: v === prefs.theme }, t(L, v as 'light' | 'dark'))))
	const aside = el('aside', {}, el('div', { class: 'brand' }, el('img', { src: './favicon.svg', alt: '' }), 'oversight'), el('div', { class: 'muted' }, t(L, 'connections')), list, form, el('div', { class: 'footer' }, lang, theme))

	const conn = connections.find(c => c.id === current)
	const main = el('main', {})
	if (!conn) main.append(el('div', { class: 'empty' }, t(L, 'none')))
	else {
		const services = document.createElement('ov-services') as OvServices
		services.lang = L
		services.getToken = () => tokenOf(conn)
		services.api = viaProxy(conn.url)
		if (conn.opsUrl) services.opsApi = viaProxy(conn.opsUrl)
		main.append(services)
	}
	root.replaceChildren(aside, main)
}

render()
