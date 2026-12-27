// The oversight IDE, laid out as the Data Gateway's: on the left the connections (each an oversight daemon and, optionally, its
// oversight-ops, through the backend's proxy) as a tree of what each one has (src/tree.ts); what is picked opens in a tab,
// drawn by the elements of @lambdaorm/oversight-ui. Over all of it, the bar (<ov-toolbar>): the menu of the application, the
// tree, the + of the connections and what the tab shown offers.
import '@lambdaorm/oversight-ui'
import { COLORS, createClient, createOpsClient, type OvToolbar } from '@lambdaorm/oversight-ui'
import { html, nothing, render, type TemplateResult } from 'lit'
import { repeat } from 'lit/directives/repeat.js'
import './app.css'
import { type Connection, forget, loadConnections, saveConnections, setToken, tokenOf } from './connections.ts'
import { icon } from './icons.ts'
import './open-service.ts'
import './source-page.ts'
import type { DefinePage } from './define-page.ts'
import './define-page.ts'
import type { OpenService } from './open-service.ts'
import { ofStage, viaProxy } from './proxy.ts'
import { close, open, restored, type Tabs } from './tabs.ts'
import type { ServiceStatus, Text } from '@lambdaorm/oversight-ui'
import { entriesOf, PROTOCOL } from './transport.ts'
import { fill, type Lang, t, type TextKey } from './texts.ts'
import { IMAGE, latestRelease, newer, type Release, REPOSITORY, wikiUrl } from './releases.ts'
import { SYSTEM, type Theme, themeOf, THEMES, variablesOf } from './themes.ts'
import { type Data, define, defined, keyOf, type Row, rowOf, type Target, treeOf, visible, words } from './tree.ts'

const KEYS = { lang: 'oversight-ide.lang', theme: 'oversight-ide.theme', panel: 'oversight-ide.panel', width: 'oversight-ide.width', folded: 'oversight-ide.folded', tabs: 'oversight-ide.tabs' }
const EVERY = 10000
const kept = (key: string): unknown => { try { return JSON.parse(localStorage.getItem(key) ?? 'null') } catch { return null } }
const keep = (key: string, value: unknown) => localStorage.setItem(key, JSON.stringify(value))

const prefs = {
	lang: (localStorage.getItem(KEYS.lang) as Lang) ?? (navigator.language.startsWith('es') ? 'es' : 'en'),
	theme: localStorage.getItem(KEYS.theme) ?? SYSTEM
}
const systemDark = matchMedia('(prefers-color-scheme: dark)')
let connections = loadConnections()
let folded = (kept(KEYS.folded) ?? {}) as Record<string, boolean>
let tabs: Tabs = restored(kept(KEYS.tabs), connections.map(c => c.id))
let menu: 'app' | { tab: string, x: number, y: number } | undefined
const data: Record<string, Data> = {}
/** What draws each open tab, made the first time it is shown: it stays while the tab is open */
const pages = new Map<string, HTMLElement>()

const root = document.getElementById('root')!
const L = () => prefs.lang
const tr = (key: TextKey) => t(prefs.lang, key)
const connection = (id: string) => connections.find(c => c.id === id)
/** The addresses of a connection, of its stage */
const apiOf = (c: Connection) => ofStage(viaProxy(c.url), c.stage)
const opsOf = (c: Connection) => c.opsUrl ? ofStage(viaProxy(c.opsUrl), c.stage) : ''
const client = (c: Connection) => createClient(apiOf(c), () => tokenOf(c))

// ---- what there is

const readAll = async (c: Connection) => {
	const api = client(c)
	const mine = data[c.id] ??= {}
	try {
		mine.status = await api.status()
		mine.error = undefined
	} catch (e) {
		mine.error = (e as Error).message
		draw()
		return
	}
	draw()
	// each one on its own: an older oversight, or a platform that doesn't answer, lacks only its part
	await Promise.all([
		api.views().then(async views => {
			mine.views = views
			mine.topology = await api.topology(undefined, views.find(v => v.default)?.name)
		}).catch(() => {}),
		api.definition().then(d => { mine.definition = d }).catch(() => {}),
		api.hosts().then(h => { mine.hosts = h }).catch(() => {}),
		// only who may change it is told
		api.things().then(x => { mine.things = x }, () => { mine.things = undefined })
	])
	draw()
	refreshPages(c.id)
}

const poll = async () => {
	if (!document.hidden) {
		await Promise.all(connections.filter(c => !folded[c.id]).map(async c => {
			if (!data[c.id]?.status) return readAll(c)
			try {
				data[c.id].status = await client(c).status()
				data[c.id].error = undefined
			} catch (e) { data[c.id].error = (e as Error).message }
		}))
		draw()
	}
	setTimeout(poll, EVERY)
}

// ---- the tabs

const show = (target: Target) => { tabs = open(tabs, target); keep(KEYS.tabs, tabs); draw() }

const leave = (gone: (target: Target) => boolean) => {
	const unsaved = tabs.list.some(x => gone(x) && (pages.get(keyOf(x)) as { unsaved?: boolean } | undefined)?.unsaved)
	if (unsaved && !confirm(tr('discard'))) return
	for (const x of tabs.list.filter(gone)) { pages.get(keyOf(x))?.remove(); pages.delete(keyOf(x)) }
	tabs = close(tabs, gone)
	keep(KEYS.tabs, tabs)
	draw()
}

const make = (target: Target): HTMLElement => {
	const c = connection(target.conn)!
	const common = { lang: L(), getToken: () => tokenOf(c), api: apiOf(c), opsApi: opsOf(c) }
	const go = (id: string) => show({ conn: c.id, kind: 'service', id })
	switch (target.kind) {
		case 'services':
			return Object.assign(document.createElement('ov-services'), common, { flat: true, tabs: ['services', 'diagram', 'current', 'history', 'traces', 'alerts'] })
		case 'view':
			return Object.assign(document.createElement('ov-services'), common, { tabs: ['diagram', 'services', 'current', 'history', 'traces', 'alerts'], tab: 'diagram', view: target.id, pinned: true })
		case 'service': {
			const node = Object.assign(document.createElement('ov-node'), common, { serviceId: target.id,
				entries: (s: ServiceStatus) => entriesOf(s).map(e => ({ name: e.name, protocol: PROTOCOL[e.protocol], url: e.url })) })
			node.addEventListener('ov-select', e => go((e as CustomEvent<{ id: string }>).detail.id))
			node.addEventListener('ov-action', () => readAll(c))
			node.addEventListener('ov-open', e => show({ conn: c.id, kind: 'open', id: `${target.id}#${(e as CustomEvent<{ name: string }>).detail.name}` }))
			return node
		}
		case 'hosts': case 'host':
			return Object.assign(document.createElement('ov-hosts'), common, target.kind === 'host' ? { host: target.id } : {})
		case 'source': {
			const page = Object.assign(document.createElement('ov-source'), { lang: L(), api: common.api, getToken: common.getToken, name: target.id })
			page.addEventListener('ov-saved', () => readAll(c))
			return page
		}
		case 'define': {
			const page = Object.assign(document.createElement('ov-define') as DefinePage, { lang: L(), api: common.api, getToken: common.getToken, ...defined(target) })
			page.addEventListener('ov-saved', async e => {
				const { section, name, fresh, warnings } = (e as CustomEvent<{ section: Parameters<typeof define>[1], name: string, fresh: boolean, warnings: string[] }>).detail
				await readAll(c)
				if (!fresh) return
				leave(x => keyOf(x) === keyOf(target))
				// a source is tried where it is edited
				const there: Target = section === 'sources' && !warnings.length ? { conn: c.id, kind: 'source', id: name } : define(c.id, section, name)
				show(there)
				if (there.kind === 'define') Object.assign(pages.get(keyOf(there))!, { warnings, saved: true })
			})
			page.addEventListener('ov-deleted', async e => {
				const { section, name, warnings } = (e as CustomEvent<{ section: string, name: string, warnings: string[] }>).detail
				const kind = section.slice(0, -1)
				leave(x => x.conn === c.id && (keyOf(x) === keyOf(target) || (x.kind === kind && x.id?.split('/').at(-1) === name)))
				if (warnings.length) dialog(tr('savedBut'), () => warnings.map(w => html`<p>${w}</p>`))
				await readAll(c)
			})
			return page
		}
		case 'open':
			return Object.assign(document.createElement('ov-open-service'), { lang: L(), getToken: () => tokenOf(c) })
		default: {
			const page = document.createElement('div')
			page.className = 'info'
			return page
		}
	}
}

const INTERVAL: Record<string, number> = { 'OV-SERVICES': 10000, 'OV-NODE': 5000, 'OV-HOSTS': 15000 }
type Element = HTMLElement & { load?: () => void, pollInterval?: number, toolbar?: OvToolbar, lang: string }

/** Only the page shown reads; the others wait as they were left */
const place = (main: HTMLElement, bar: OvToolbar) => {
	const target = tabs.list.find(x => keyOf(x) === tabs.active)
	const key = target && keyOf(target)
	for (const [k, page] of pages as Map<string, Element>) {
		if (page.lang !== L()) page.lang = L()
		if (k === key || page.hidden) continue
		page.hidden = true
		if (page.tagName in INTERVAL) page.pollInterval = 0
		if (page.tagName === 'OV-SERVICES') page.toolbar = undefined
	}
	if (!target || !key) { Object.assign(bar, { tools: {}, search: undefined }); return }
	let page = pages.get(key) as Element | undefined
	const fresh = !page
	if (!page) {
		page = make(target) as Element
		pages.set(key, page)
	}
	if (page.tagName === 'OV-SERVICES') page.toolbar = bar
	else Object.assign(bar, { tools: { ...target.kind === 'open' ? {} : { refresh: { run: () => { page?.load ? page.load() : readAll(connection(target.conn)!) } } } }, search: undefined })
	if (fresh) main.append(page)
	else if (page.hidden) {
		page.hidden = false
		if (page.tagName in INTERVAL) page.pollInterval = INTERVAL[page.tagName]
		page.load?.()
	}
	if (page.classList.contains('info')) render(info(target), page)
	// its status may come after the tab, restored
	if (target.kind === 'source') Object.assign(page, { services: serviceNames(target.conn) })
	if (target.kind === 'define') Object.assign(page, { things: data[target.conn]?.things, groups: groupsOf(target.conn) })
	if (target.kind === 'open') (page as unknown as OpenService).entry ??= entryOf(target)
}

const serviceNames = (conn: string) => (data[conn]?.status?.services ?? []).map(s => s.name).sort((a, b) => a.localeCompare(b))

const groupsOf = (conn: string) => [...new Set((data[conn]?.status?.services ?? []).map(s => s.group).filter((g): g is string => !!g))].sort()

/** Where the service of a tab answers, once its state is known: what the person wrote since stays */
const entryOf = (target: Target) => {
	const [id, name] = target.id!.split('#')
	const service = data[target.conn]?.status?.services.find(s => s.id === id)
	return service && entriesOf(service).find(e => e.name === name)
}

const refreshPages = (conn: string) => {
	const target = tabs.list.find(x => keyOf(x) === tabs.active)
	const page = target && target.conn === conn ? pages.get(keyOf(target)) : undefined
	if (page?.classList.contains('info')) render(info(target!), page)
}

type Tested = { ok: boolean, error?: string | null, found: number, ms: number } | 'busy'
/** How the last test of each signal ended, by the key of its tab */
const tested = new Map<string, Tested>()

const signalTest = (target: Target, signal: 'logs' | 'metrics' | 'traces' | 'alerts', name: string) => {
	const c = connection(target.conn)
	if (!c?.opsUrl) return html`<p class="muted">${tr('noOps')}</p>`
	const last = tested.get(keyOf(target))
	const run = async () => {
		const set = (value: Tested) => { tested.set(keyOf(target), value); refreshPages(target.conn) }
		set('busy')
		try { set(await createOpsClient(opsOf(c), () => tokenOf(c)).test(signal, name)) } catch (e) { set({ ok: false, error: (e as Error).message, found: 0, ms: 0 }) }
	}
	return html`<p><button type="button" ?disabled=${last === 'busy'} @click=${run}>${tr(last === 'busy' ? 'testing' : 'test')}</button></p>
		${!last || last === 'busy' ? nothing : html`<div class="result ${last.ok ? '' : 'bad'}" role=${last.ok ? 'status' : 'alert'}><strong>${tr(last.ok ? 'answers' : 'notReached')}</strong>${last.ok ? html` · ${last.ms} ms${last.found ? nothing : html`<p class="muted">${tr(signal === 'alerts' ? 'noneFires' : 'found')}${signal === 'alerts' ? '' : ': 0'}</p>`}` : html`<p>${last.error}</p>`}</div>`}`
}

/** A signal, a network or a volume: what the scenario says of it */
const info = (target: Target): TemplateResult => {
	const d = data[target.conn]?.definition
	if (!d) return html`<p class="muted">${data[target.conn]?.error ?? tr('loading')}</p>`
	const chip = (text: string, on = false, to?: Target) => to ? html`<button class="chip" @click=${() => show(to)}>${text}</button>` : html`<span class="chip ${on ? 'on' : ''}">${text}</span>`
	const row = (label: TextKey, value: unknown) => value ? html`<dt>${tr(label)}</dt><dd>${value}</dd>` : nothing
	if (target.kind === 'signal') {
		const s = d.observability.find(x => `${x.signal}/${x.name}` === target.id)
		if (!s) return html`<p class="muted">${tr('gone')}</p>`
		return html`<h2>${icon('signal', 18)}${tr(s.signal)}</h2><dl>
			${row('store', s.name)}${row('adapter', chip(s.adapter, true))}
			${row('address', s.url && (/^https?:\/\//.test(s.url) && s.signal === 'ui' && !s.url.includes('{{') ? html`<a href=${s.url} target="_blank" rel="noopener noreferrer">${s.url}</a>` : html`<code>${s.url}</code>`))}</dl>${s.signal === 'logs' || s.signal === 'metrics' || s.signal === 'traces' || s.signal === 'alerts' ? signalTest(target, s.signal, s.name) : nothing}`
	}
	const network = d.networks?.find(x => target.kind === 'network' && x.name === target.id)
	const volume = d.volumes?.find(x => target.kind === 'volume' && x.name === target.id)
	const x = network ?? volume
	if (!x) return html`<p class="muted">${tr('gone')}</p>`
	const mapped = volume?.mapped
	const title = words(x.title, L())
	return html`<h2>${icon(network ? 'network' : 'volume', 18)}${x.name}</h2><dl>
		${row('title', title !== x.name ? title : undefined)}${row('description', words(x.description, L()))}
		${row('onPlatform', network ? html`<code>${network.network}</code>` : mapped && html`<code>${mapped.source}</code>${mapped.type ? chip(mapped.type) : nothing}`)}
		${row('services', x.services.length ? x.services.map(id => chip(id.split('/').at(-1)!, false, { conn: target.conn, kind: 'service', id })) : undefined)}</dl>`
}

// ---- the dialogs

const dialog = (title: string, body: (done: () => void) => unknown) => {
	const box = document.createElement('dialog')
	const done = () => box.close()
	box.addEventListener('close', () => box.remove())
	// a click out of it closes it, unless something is being written
	box.addEventListener('mousedown', e => { if (e.target === box && !box.querySelector('form')) done() })
	const fill = (title: string, body: unknown) => render(html`<header><strong>${title}</strong><button type="button" class="tool" aria-label=${tr('close')} title=${tr('close')} @click=${done}>${icon('close')}</button></header>${body}`, box)
	document.body.append(box)
	fill(title, body(done))
	box.showModal()
	return Object.assign(box, { fill })
}

const askConnection = (c?: Connection) => dialog(tr(c ? 'editConnection' : 'newConnection'), done => {
	const submit = (e: SubmitEvent) => {
		e.preventDefault()
		const form = e.target as HTMLFormElement
		const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement
		for (const name of ['url', 'ops']) {
			const f = field(name)
			if (!f.value.trim()) continue
			try { viaProxy(f.value) } catch {
				f.setCustomValidity(tr('badUrl'))
				f.reportValidity()
				f.addEventListener('input', () => f.setCustomValidity(''), { once: true })
				return
			}
		}
		const token = field('token').value || (c ? tokenOf(c) ?? '' : '')
		const next: Connection = { id: c?.id ?? crypto.randomUUID(), name: field('name').value.trim(), url: field('url').value.trim(), opsUrl: field('ops').value.trim() || undefined, stage: field('stage').value || undefined, remember: field('remember').checked }
		connections = c ? connections.map(x => x.id === c.id ? next : x) : [...connections, next]
		saveConnections(connections)
		setToken(next, token)
		// what was open of it was of the address it had
		for (const x of tabs.list.filter(x => x.conn === next.id)) { pages.get(keyOf(x))?.remove(); pages.delete(keyOf(x)) }
		delete data[next.id]
		done()
		if (!c) show({ conn: next.id, kind: 'services' })
		readAll(next)
	}
	const input = (name: string, label: TextKey, hint: TextKey | undefined, value: string, more: { type?: string, required?: boolean } = {}) => html`<label>${tr(label)}
		<input name=${name} type=${more.type ?? 'text'} ?required=${more.required} .value=${value} autocomplete="off" spellcheck="false">${hint ? html`<small>${tr(hint)}</small>` : nothing}</label>`
	const stages = document.createElement('select')
	stages.name = 'stage'
	const fill = (all: { name: string, title: Text, default: boolean }[]) => render(html`<option value="" ?selected=${!c?.stage}>${tr('defaultStage')}${all.filter(s => s.default).map(s => ` (${s.name})`)}</option>
		${all.filter(s => !s.default).map(s => html`<option value=${s.name} ?selected=${s.name === c?.stage}>${s.name}${words(s.title, L()) === s.name ? nothing : ` · ${words(s.title, L())}`}</option>`)}`, stages)
	/** The stages of what is written, as soon as it answers */
	const ask = async (form?: HTMLFormElement | null) => {
		const value = (name: string) => (form?.elements.namedItem(name) as HTMLInputElement | null)?.value.trim()
		try {
			const token = value('token') || (c && tokenOf(c))
			fill(await createClient(viaProxy(value('url') || c?.url || ''), () => token || undefined).stages() ?? [])
		} catch { /* it is told when it is opened */ }
	}
	fill(c?.stage ? [{ name: c.stage, title: c.stage, default: false }] : [])
	if (c) ask()
	return html`<form @submit=${submit} @change=${(e: Event) => { if (['url', 'token'].includes((e.target as HTMLInputElement).name)) ask((e.currentTarget as HTMLFormElement)) }}>
		${input('name', 'name', undefined, c?.name ?? '', { required: true })}
		${input('url', 'url', 'urlHint', c?.url ?? '', { type: 'url', required: true })}
		${input('ops', 'opsUrl', 'opsHint', c?.opsUrl ?? '', { type: 'url' })}
		${input('token', 'token', c && tokenOf(c) ? 'tokenKept' : 'tokenHint', '', { type: 'password' })}
		<label>${tr('stage')}${stages}<small>${tr('stageHint')}</small></label>
		<label class="check"><input name="remember" type="checkbox" .checked=${c?.remember ?? false}>${tr('remember')}</label>
		<footer><button type="button" @click=${done}>${tr('cancel')}</button><button class="primary">${tr(c ? 'save' : 'add')}</button></footer></form>`
})

const askRemove = (c: Connection) => dialog(c.name, done => html`<p>${tr('removeAsk')}</p><footer><button type="button" @click=${done}>${tr('cancel')}</button>
	<button type="button" class="primary" @click=${() => {
		done()
		forget(c)
		connections = connections.filter(x => x.id !== c.id)
		saveConnections(connections)
		delete data[c.id]
		leave(x => x.conn === c.id)
	}}>${tr('remove')}</button></footer>`)

/** A theme with its own colors, not the ones of the page: a card with a text, a muted line and a button */
const swatch = (label: string, on: boolean, themes: Theme[], pick: () => void) => html`<button type="button" role="radio" aria-checked=${on ? 'true' : 'false'} class="swatch ${on ? 'on' : ''}" @click=${pick}>
	<span class="preview">${themes.map(({ colors: c }) => html`<span class="half" style="background:${c.background}"><span class="card" style="background:${c.surface};border-color:${c.border}">
		<span class="line" style="background:${c.text};width:70%"></span><span class="line" style="background:${c.muted};width:45%"></span><span class="pill" style="background:${c.primary}"></span></span></span>`)}</span>
	<span>${label}</span></button>`

const askPreferences = () => {
	const again = () => { draw(); box.fill(tr('preferences'), preferences()) }
	const set = (key: 'lang' | 'theme', value: string) => { (prefs as Record<string, string>)[key] = value; localStorage.setItem(KEYS[key], value); again() }
	const preferences = (): TemplateResult => html`<div class="prefs"><strong id="language">${tr('language')}</strong>
		<div class="pills" role="radiogroup" aria-labelledby="language">${[['en', 'English'], ['es', 'Español']].map(([v, name]) => html`<button type="button" role="radio" lang=${v} aria-checked=${v === prefs.lang ? 'true' : 'false'} class="choice ${v === prefs.lang ? 'on' : ''}" @click=${() => set('lang', v)}>${name}</button>`)}</div>
		<strong id="theme">${tr('theme')}</strong>
		<div class="swatches" role="radiogroup" aria-labelledby="theme">${swatch(tr('system'), !THEMES.some(x => x.id === prefs.theme), [themeOf('light', false), themeOf('dark', true)], () => set('theme', SYSTEM))}
			${THEMES.map(x => swatch(x.id === 'light' || x.id === 'dark' ? tr(x.id) : x.name, x.id === prefs.theme, [x], () => set('theme', x.id)))}</div></div>`
	const box = dialog(tr('preferences'), preferences)
	box.classList.add('wide')
}

const OUT = { target: '_blank', rel: 'noopener noreferrer' }
const link = (url: string, text: string) => html`<a href=${url} target=${OUT.target} rel=${OUT.rel}>${text}</a>`
/** What the desktop app gives the page (ide-desktop/src/preload.cjs) */
const desktop = () => (window as { oversightDesktop?: { platform?: string, checkForUpdates?: () => Promise<void> } }).oversightDesktop

/** The desktop app looks for its updates and installs them; the web one says how to take its image */
const askUpdate = () => {
	const app = desktop()
	if (app?.checkForUpdates) { app.checkForUpdates().catch(() => undefined); return }
	const current = __APP_VERSION__
	const box = dialog(tr('update'), () => html`<p class="muted">${tr('checkingUpdates')}</p>`)
	const told = (latest?: Release) => latest && newer(latest.version, current)
		? html`<p role="status"><strong>${fill(tr('updateAvailable'), { version: latest.version, current })}</strong></p><p class="muted">${tr('updateHowWeb')}</p>
			<pre>docker pull ${IMAGE}:${latest.version}</pre><p>${link(latest.url, tr('releaseNotes'))}</p>`
		: html`<p role="status">${fill(tr('upToDate'), { version: current })}</p>`
	latestRelease().then(latest => box.fill(tr('update'), told(latest)), (e: Error) => box.fill(tr('update'), html`<p role="alert">${fill(tr('updateFailed'), { error: e.message })}</p>`))
}

const askAbout = () => {
	const app = desktop()
	const row = (label: TextKey, value: unknown) => html`<dt>${tr(label)}</dt><dd>${value}</dd>`
	dialog(tr('about'), () => html`<p><strong>oversight IDE</strong><br><span class="muted">${tr('aboutText')}</span></p>
		<dl>${row('version', __APP_VERSION__)}${row('runsAs', app ? fill(tr('runsDesktop'), { platform: app.platform ?? '' }) : tr('runsWeb'))}
			${row('source', link(REPOSITORY, 'github.com/lambda-orm/oversight'))}${row('wiki', link(wikiUrl(L()), 'lambda-orm.github.io/oversight-wiki'))}${row('license', 'Elastic License 2.0')}</dl>`)
}

// ---- the tree

const fold = (key: string, closed: boolean) => { folded = { ...folded, [key]: closed }; keep(KEYS.folded, folded); draw() }
const dot = (state: string) => html`<span class="dot" style="background:var(--ov-${state}, ${(COLORS as Record<string, string>)[state] ?? COLORS.unknown})"></span>`

/** ↑ ↓ go from a row to the next; → and ← unfold and fold */
const treeKey = (e: KeyboardEvent, row: Row, isOpen: boolean | undefined, act: () => void) => {
	const at = e.currentTarget as HTMLElement
	const rows = [...root.querySelectorAll<HTMLElement>('[role=treeitem]')]
	const go = (step: number) => rows[rows.indexOf(at) + step]?.focus()
	if (e.key === 'ArrowDown') go(1)
	else if (e.key === 'ArrowUp') go(-1)
	else if (e.key === 'ArrowRight') { if (isOpen === false) fold(row.key, false); else go(1) }
	else if (e.key === 'ArrowLeft') { if (isOpen) fold(row.key, true); else go(-1) }
	else if (e.key === 'Enter' || e.key === ' ') act()
	else return
	e.preventDefault()
}

/** What is typed to find a service, by connection */
const searches: Record<string, string> = {}
const rowsOf = (conn: string) => treeOf(conn, data[conn] ?? {}, L(), searches[conn])

const searchBox = (conn: string, level: number, none: boolean) => html`<div class="search" style="padding-left:${6 + level * 14}px"><input type="search" aria-label=${tr('searchServices')} placeholder=${tr('searchServices')} .value=${searches[conn] ?? ''}
	@input=${(e: Event) => { searches[conn] = (e.target as HTMLInputElement).value; draw() }}>${none && searches[conn] ? html`<p class="muted">${tr('noneFound')}</p>` : nothing}</div>`

const treeRow = (conn: string) => ({ row, level, open: isOpen }: ReturnType<typeof visible>[number]) => {
	const on = !!row.target && keyOf(row.target) === tabs.active
	const act = () => {
		if (row.target) { if (isOpen === false) fold(row.key, false); show(row.target) }
		else if (isOpen !== undefined) fold(row.key, isOpen)
	}
	const action = (shape: 'edit' | 'plus', key: TextKey, to?: Target) => to ? html`<button type="button" class="tool small ${shape}" aria-label=${`${tr(key)}: ${row.label}`} title=${tr(key)}
		@click=${(e: Event) => { e.stopPropagation(); show(to) }} @keydown=${(e: Event) => e.stopPropagation()}>${icon(shape, 14)}</button>` : nothing
	return html`<div class="row ${on ? 'on' : ''} ${row.faint ? 'faint' : ''}" role="treeitem" tabindex="0" aria-level=${level + 1} aria-selected=${on ? 'true' : 'false'} aria-expanded=${isOpen === undefined ? nothing : String(isOpen)}
		style="padding-left:${6 + level * 14}px" title=${row.title ?? row.label} @click=${act} @keydown=${(e: KeyboardEvent) => treeKey(e, row, isOpen, act)}>
		<span class="chevron ${isOpen ? 'open' : ''}" @click=${(e: Event) => { if (isOpen === undefined) return; e.stopPropagation(); fold(row.key, isOpen) }}>${isOpen === undefined ? nothing : icon('chevron', 14)}</span>
		<span class="icon">${icon(row.icon, 15)}</span><span class="label">${row.label}</span>${row.note ? html`<span class="note">${row.note}</span>` : nothing}${row.edit || row.add ? html`<span class="actions">${action('edit', 'edit', row.edit)}${action('plus', 'add', row.add)}</span>` : nothing}${row.state ? dot(row.state) : nothing}</div>${row.search && isOpen ? searchBox(conn, level + 1, !row.children?.length) : nothing}`
}

const card = (c: Connection) => {
	const isOpen = !folded[c.id]
	const d = data[c.id] ?? {}
	const small = (name: 'refresh' | 'edit' | 'trash', label: TextKey, run: () => void) => html`<button type="button" class="tool small" aria-label=${tr(label)} title=${tr(label)} @click=${run}>${icon(name, 14)}</button>`
	const toggle = () => { fold(c.id, isOpen); if (!isOpen) readAll(c) }
	return html`<section class="connection">
		<header><button type="button" class="head" aria-expanded=${String(isOpen)} title=${c.url} @click=${toggle}><span class="chevron ${isOpen ? 'open' : ''}">${icon('chevron', 14)}</span>
			<span class="icon accent">${icon('connection', 15)}</span><strong>${c.name}</strong><small>${c.stage ? `${c.stage} · ` : ''}${c.url}</small></button>
			${small('edit', 'editConnection', () => askConnection(c))}${small('trash', 'remove', () => askRemove(c))}${small('refresh', 'refresh', () => readAll(c))}</header>
		${!isOpen ? nothing : html`${d.error ? html`<p class="error" role="alert">${d.error}</p>` : nothing}
			${d.status ? html`<div role="tree" aria-label=${c.name}>${repeat(visible(rowsOf(c.id), folded), x => x.row.key, treeRow(c.id))}</div>` : d.error ? nothing : html`<p class="muted">${tr('loading')}</p>`}`}
	</section>`
}

// ---- all of it

const label = (target: Target) => {
	const row = rowOf(treeOf(target.conn, data[target.conn] ?? {}, L()), target)
	if (target.kind === 'define') {
		const { section, name } = defined(target)
		const kind = tr(section === 'nodes' ? 'otherNodes' : section)
		return { text: name === section ? kind : `${name || tr('newOne')} · ${kind}`, icon: icon(name ? 'edit' : 'plus', 14), state: undefined }
	}
	if (target.kind === 'open') {
		const [id, name] = target.id!.split('#')
		return { text: `${id.split('/').at(-1)} · ${name}`, icon: icon('open', 14), state: undefined }
	}
	return { text: row?.label ?? (target.id?.split('/').at(-1) || tr(target.kind === 'hosts' ? 'hosts' : 'services')), icon: icon(row?.icon ?? 'service', 14), state: row?.state }
}

const tabItem = (target: Target) => {
	const key = keyOf(target)
	const on = key === tabs.active
	const { text, icon: shape, state } = label(target)
	const name = connection(target.conn)?.name
	return html`<div class="tab ${on ? 'on' : ''}" title=${`${text} · ${name}`} @auxclick=${(e: MouseEvent) => { if (e.button === 1) { e.preventDefault(); leave(x => keyOf(x) === key) } }}
		@contextmenu=${(e: MouseEvent) => { e.preventDefault(); menu = { tab: key, x: e.clientX, y: e.clientY }; draw() }}>
		<button type="button" role="tab" aria-selected=${on ? 'true' : 'false'} @click=${() => show(target)}>${shape}<span>${text}</span>${connections.length > 1 ? html`<small>${name}</small>` : nothing}${state && state !== 'running' ? dot(state) : nothing}</button>
		<button type="button" class="x" aria-label=${tr('close')} title=${tr('close')} @click=${() => leave(x => keyOf(x) === key)}>${icon('close', 13)}</button></div>`
}

const togglePanel = () => { localStorage.setItem(KEYS.panel, root.classList.toggle('alone') ? 'hidden' : 'shown'); draw() }

const resize = (e: PointerEvent) => {
	const grip = e.currentTarget as HTMLElement
	grip.setPointerCapture(e.pointerId)
	const move = (m: PointerEvent) => { root.style.setProperty('--tree', `${Math.max(180, Math.min(m.clientX, innerWidth / 2))}px`) }
	grip.addEventListener('pointermove', move)
	grip.addEventListener('pointerup', () => { grip.removeEventListener('pointermove', move); localStorage.setItem(KEYS.width, root.style.getPropertyValue('--tree')) }, { once: true })
}

const item = (shape: Parameters<typeof icon>[0], key: TextKey, run: () => void) => html`<button type="button" role="menuitem" @click=${() => { menu = undefined; draw(); run() }}>${icon(shape)}${tr(key)}</button>`

/** The colors of the theme, where the elements take them from */
const paint = () => {
	const theme = themeOf(prefs.theme, systemDark.matches)
	const { style, dataset } = document.documentElement
	if (dataset.theme === theme.id) return
	dataset.theme = theme.id
	style.colorScheme = theme.dark ? 'dark' : 'light'
	for (const [name, value] of Object.entries(variablesOf(theme))) style.setProperty(name, value)
}

function draw () {
	paint()
	document.documentElement.lang = prefs.lang
	const ofTab = typeof menu === 'object' ? menu : undefined
	render(html`<ov-toolbar .lang=${L()}><div slot="start" class="lead">
			<div class="menu"><button type="button" class="app" aria-haspopup="menu" aria-expanded=${String(menu === 'app')} @click=${(e: Event) => { e.stopPropagation(); menu = menu === 'app' ? undefined : 'app'; draw() }}><img src="./favicon.svg" alt="">oversight${icon('down', 14)}</button>
				${menu === 'app' ? html`<div class="popover" role="menu">${item('settings', 'preferences', askPreferences)}${item('book', 'wiki', () => { window.open(wikiUrl(L()), '_blank', 'noopener,noreferrer') })}${item('refresh', 'update', askUpdate)}${item('info', 'about', askAbout)}</div>` : nothing}</div>
			<span class="sep"></span>
			<button type="button" class="tool" aria-label=${tr('panel')} title=${tr('panel')} aria-pressed=${String(!root.classList.contains('alone'))} @click=${togglePanel}>${icon('panel', 18)}</button>
			<button type="button" class="tool" aria-label=${tr('newConnection')} title=${tr('newConnection')} @click=${() => askConnection()}>${icon('plus', 18)}</button></div></ov-toolbar>
		<aside aria-label=${tr('connections')}><div class="connections"><strong>${tr('connections')}</strong><button type="button" class="tool small" aria-label=${tr('newConnection')} title=${tr('newConnection')} @click=${() => askConnection()}>${icon('plus', 14)}</button></div>${connections.length ? repeat(connections, c => c.id, card) : html`<p class="muted">${tr('none')}</p>`}</aside>
		<div class="grip" title=${tr('resize')} @pointerdown=${resize}></div>
		<main><div class="tabs" role="tablist">${repeat(tabs.list, keyOf, tabItem)}</div>
			${tabs.list.length ? nothing : html`<div class="empty">${tr(connections.length ? 'pick' : 'none')}</div>`}<div class="pages" ?hidden=${!tabs.list.length}></div></main>
		${ofTab ? html`<div class="popover" role="menu" style="position:fixed;left:${ofTab.x}px;top:${ofTab.y}px">${item('close', 'close', () => leave(x => keyOf(x) === ofTab.tab))}
			${item('close', 'closeOthers', () => leave(x => keyOf(x) !== ofTab.tab))}${item('close', 'closeAll', () => leave(() => true))}</div>` : nothing}`, root)
	place(root.querySelector<HTMLElement>('.pages')!, root.querySelector('ov-toolbar')!)
}

systemDark.addEventListener('change', draw)
addEventListener('click', () => { if (menu) { menu = undefined; draw() } })
addEventListener('keydown', e => { if (e.key === 'Escape' && menu) { menu = undefined; draw() } })
root.classList.toggle('alone', localStorage.getItem(KEYS.panel) === 'hidden')
const width = localStorage.getItem(KEYS.width)
if (width) root.style.setProperty('--tree', width)
// the first time there is what to see
if (!tabs.list.length && connections[0] && !localStorage.getItem(KEYS.tabs)) tabs = open(tabs, { conn: connections[0].id, kind: 'services' })
draw()
poll()
