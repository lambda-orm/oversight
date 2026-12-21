import assert from 'node:assert/strict'
import { afterEach, test } from 'node:test'
import { createClient, OversightError, segment } from '../src/client.ts'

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
