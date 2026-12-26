import assert from 'node:assert/strict'
import { test } from 'node:test'
import { entriesOf, eventsOf, headersOf, join, Mcp, operationsOf } from '../src/transport.ts'

const stream = (...parts: string[]) => new ReadableStream<Uint8Array>({ start (c) { for (const p of parts) c.enqueue(new TextEncoder().encode(p)); c.close() } })

test('how a service is opened: its endpoints, else its ports', () => {
	assert.deepEqual(entriesOf({ name: 'gw', endpoints: [{ name: 'REST', url: 'http://gw:1/a', docs: '/openapi.json' }, { name: 'live', url: 'ws://gw:2/b' }, { name: 'agents', url: 'http://gw:1/mcp', protocol: 'mcp' }, { name: 'no', url: 'http://gw:3', protocol: 'grpc' }], ports: [{ port: 9 }] }), [
		{ name: 'REST', protocol: 'http', url: 'http://gw:1/a', docs: '/openapi.json' }, { name: 'live', protocol: 'websocket', url: 'http://gw:2/b' }, { name: 'agents', protocol: 'mcp', url: 'http://gw:1/mcp' }])
	assert.deepEqual(entriesOf({ name: 'oversight', ports: [{ port: 9480, name: 'http', protocol: 'http' }], protocols: ['http', 'mcp'] }).map(e => [e.name, e.protocol, e.url]),
		[['http', 'http', 'http://oversight:9480'], ['mcp', 'mcp', 'http://oversight:9480/mcp']])
	assert.deepEqual(entriesOf({ name: 'gw', ports: [{ port: 3, name: 'websocket', protocol: 'http' }] }).map(e => e.protocol), ['websocket'])
	assert.deepEqual(entriesOf({ name: 'db', ports: [{ port: 5432, name: 'postgres', protocol: 'tcp' }], protocols: ['postgresql'] }), [])
})

test('the events of a stream, however it is cut', async () => {
	const events = []
	for await (const e of eventsOf(stream(': hi\n\nevent: a\r', '\nid: 1\r\nda', 'ta: {"x":\r\ndata: 1}\r\n\r\n', 'data:b\n\n', 'data: half'))) events.push(e)
	assert.deepEqual(events, [{ event: 'a', id: '1', data: '{"x":\n1}' }, { event: 'message', data: 'b' }])
})

test('headers, addresses and the operations of an OpenAPI', () => {
	assert.deepEqual(headersOf('X-A: b:c\n\nnothing\n Y : z '), { 'X-A': 'b:c', Y: 'z' })
	assert.equal(join('http://gw:1/a?x=1', '/openapi.json'), 'http://gw:1/openapi.json')
	const api = { components: { schemas: { Q: { type: 'object', properties: { query: { type: 'string', example: 'Orders' }, n: { type: 'integer' } } } } },
		paths: { '/q': { parameters: [], post: { summary: 'Run', requestBody: { content: { 'application/json': { schema: { $ref: '#/components/schemas/Q' } } } } }, get: {} } } }
	assert.deepEqual(operationsOf(api), [{ method: 'POST', path: '/q', summary: 'Run', body: { query: 'Orders', n: 0 } }, { method: 'GET', path: '/q', summary: undefined }])
	assert.deepEqual(operationsOf(null), [])
})

test('an MCP server: hello, its session, what it has, by JSON or by events', async () => {
	const seen: { method: string, session: string | null }[] = []
	const mcp = new Mcp(async init => {
		const m = JSON.parse(init.body as string)
		seen.push({ method: m.method, session: new Headers(init.headers).get('mcp-session-id') })
		if (m.id === undefined) return new Response(null, { status: 202 })
		if (m.method === 'initialize') return Response.json({ id: m.id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} } } }, { headers: { 'Mcp-Session-Id': 's' } })
		if (m.method === 'tools/list') return new Response(stream('data: {"method":"notifications/x"}\n\n', `data: ${JSON.stringify({ id: m.id, result: { tools: [{ name: 'a' }] } })}\n\n`), { headers: { 'content-type': 'text/event-stream' } })
		return Response.json({ id: m.id, error: { message: 'no' } })
	})
	const { tools, prompts } = await mcp.open()
	assert.deepEqual([tools.map(x => x.name), prompts], [['a'], []])
	assert.deepEqual(seen.map(x => x.session), [null, 's', 's'])
	await assert.rejects(mcp.request('tools/call'), /no/)
})
