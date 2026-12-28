import assert from 'node:assert/strict'
import { afterEach, test } from 'node:test'
import { createClient, createOpsClient, OversightError, query, segment } from '../src/client.ts'
import { linksOf } from '../src/tool-links.ts'

const real = globalThis.fetch
afterEach(() => { globalThis.fetch = real })

/** Records each request and answers with `answer` */
const fake = (answer: (url: string, init: RequestInit) => Response) => {
	const calls: { url: string, init: RequestInit }[] = []
	globalThis.fetch = (async (url: string, init: RequestInit) => { calls.push({ url, init }); return answer(url, init) }) as typeof fetch
	return calls
}
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

test('a node id travels as one segment', () => {
	assert.equal(segment('cloud/otel-collector'), 'cloud%2Fotel-collector')
})

test('routes, method and credential', async () => {
	const calls = fake(() => json({ lines: [{ instance: 'a', stream: 'stdout', text: 'x' }], ok: true }))
	const c = createClient('/oversight/', () => 'tok')
	assert.deepEqual(await c.logs('cloud/api', 50), [{ instance: 'a', stream: 'stdout', text: 'x' }])
	await c.act('cloud/api', 'restart')
	assert.equal(calls[0].url, '/oversight/v1/services/cloud%2Fapi/logs?tail=50')
	assert.equal(calls[1].url, '/oversight/v1/services/cloud%2Fapi/restart')
	assert.equal(calls[1].init.method, 'POST')
	assert.equal((calls[1].init.headers as Record<string, string>).Authorization, 'Bearer tok')
})

test('what a view shows, and the views there are', async () => {
	const calls = fake(url => url.endsWith('/v1/views') ? json({ views: [{ name: 'team', title: 'Team', default: true }] }) : json({}))
	const c = createClient('/o')
	assert.deepEqual((await c.views()).map(v => v.name), ['team'])
	await c.status(undefined, 'team')
	await c.status()
	await c.topology(undefined, 'a b')
	await c.allStats(undefined, 'team')
	await c.service('cloud/api', undefined, 'team/seller')
	await c.service('cloud/api')
	assert.deepEqual(calls.map(x => x.url), ['/o/v1/views', '/o/v1/status?view=team', '/o/v1/status', '/o/v1/topology?view=a%20b', '/o/v1/stats?view=team',
		'/o/v1/services/cloud%2Fapi?view=team&role=seller', '/o/v1/services/cloud%2Fapi'])
	// an oversight without views
	fake(() => json({ error: 'not found' }, 404))
	assert.deepEqual(await createClient('/o').views(), [])
	fake(() => json({ error: 'a credential is needed' }, 401))
	await assert.rejects(createClient('/o').views())
})

test('no token, no Authorization header', async () => {
	const calls = fake(() => json({ status: 'ok' }))
	await createClient('/o').live()
	assert.equal((calls[0].init.headers as Record<string, string>).Authorization, undefined)
})

test('an error carries the API message and status', async () => {
	fake(() => json({ error: 'a credential is needed' }, 401))
	await assert.rejects(createClient('/o').status(), (e: unknown) =>
		e instanceof OversightError && e.status === 401 && e.message === 'a credential is needed')
})

test('the telemetry client and the stats routes', async () => {
	const calls = fake(url => json(url.includes('/logs') ? { lines: [] } : url.includes('/metrics/') ? { series: [] } : url.endsWith('/metrics') ? { presets: ['up'] } : { instances: [] }))
	const ops = createOpsClient('/oversight-ops', () => 'tok')
	await ops.logs('cloud/api', { since: 900, limit: 100, contains: 'a b' })
	assert.deepEqual(await ops.presets('cloud/api'), ['up'])
	await ops.metric('cloud/api', 'httpP95', 3600)
	await createClient('/oversight').stats('cloud/api')
	assert.deepEqual(calls.map(c => c.url), [
		'/oversight-ops/v1/services/cloud%2Fapi/logs?since=900&limit=100&contains=a%20b',
		'/oversight-ops/v1/services/cloud%2Fapi/metrics',
		'/oversight-ops/v1/services/cloud%2Fapi/metrics/httpP95?range=3600',
		'/oversight/v1/services/cloud%2Fapi/stats'
	])
	assert.equal(query({ a: 1, b: undefined, c: '' }), '?a=1')
	assert.equal(query({}), '')
})

test('the links to the tools: of a service and of a trace, only addresses of the web', async () => {
	const links = [{ signal: 'logs', tool: 'Grafana', url: 'https://g/x' }, { signal: 'logs', tool: 'Bad', url: 'javascript:alert(1)' }, { signal: 'traces', tool: 'Jaeger', url: 'http://j' }]
	const calls = fake(() => json({ links }))
	const ops = createOpsClient('/ops')
	const got = await ops.links('cloud/api', 900)
	await ops.traceLinks('ab12')
	assert.deepEqual(calls.map(c => c.url), ['/ops/v1/services/cloud%2Fapi/links?since=900', '/ops/v1/traces/ab12/links'])
	assert.deepEqual(linksOf(got, 'logs').map(l => l.tool), ['Grafana'])
	assert.deepEqual(linksOf(undefined, 'logs'), [])
})

test('a view as one of its roles sees it', async () => {
	const calls = fake(() => json({}))
	const c = createClient('/o')
	await c.status(undefined, 'team/seller')
	await c.topology(undefined, 'team/seller')
	await c.allStats(undefined, 'team')
	await c.service('cloud/api', undefined, 'team/seller')
	await c.service('cloud/api')
	assert.deepEqual(calls.map(x => x.url), ['/o/v1/status?view=team&role=seller', '/o/v1/topology?view=team&role=seller', '/o/v1/stats?view=team',
		'/o/v1/services/cloud%2Fapi?view=team&role=seller', '/o/v1/services/cloud%2Fapi'])
})
