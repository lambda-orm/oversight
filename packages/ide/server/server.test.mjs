// The backend of the IDE: the proxy reaches only its targets, forwards the request without the browser's own headers,
// serves the app, and in desktop mode answers only the app's page with this run's token.
import assert from 'node:assert/strict'
import http from 'node:http'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { test } from 'node:test'
import { createServer, offered, targetOf, targetsOf } from './server.mjs'

const b64 = (s) => Buffer.from(s).toString('base64url')
const listen = (server) => new Promise(resolve => server.listen(0, '127.0.0.1', () => resolve(server.address().port)))

test('targetsOf: * or origins; targetOf: only those, http(s), no user', () => {
	assert.equal(targetsOf('*'), '*')
	const allowed = targetsOf('http://oversight:9480/x, nonsense')
	assert.deepEqual([...allowed], ['http://oversight:9480'])
	assert.equal(targetOf(`/ov/${b64('http://oversight:9480/base')}/v1/status?x=1`, allowed).url.toString(), 'http://oversight:9480/base/v1/status?x=1')
	assert.equal(targetOf(`/ov/${b64('http://other:1')}/v1/status`, allowed).status, 403)
	assert.equal(targetOf(`/ov/${b64('file:///etc/passwd')}/`, '*').status, 400)
	assert.equal(targetOf(`/ov/${b64('http://u:p@oversight:9480')}/`, '*').status, 400)
	assert.equal(targetOf('/nope', '*').status, 404)
})

test('the proxy forwards to the daemon, drops cookies and Origin, keeps the credential', async () => {
	let seen
	const daemon = http.createServer((req, res) => { seen = req; res.writeHead(200, { 'content-type': 'application/json', 'set-cookie': 'x=1' }); res.end('{"site":"main"}') })
	const dport = await listen(daemon)
	const dist = fs.mkdtempSync(path.join(os.tmpdir(), 'ov-ide-'))
	fs.writeFileSync(path.join(dist, 'index.html'), '<div id="root"></div>')
	const ide = createServer({ dist, targets: targetsOf(`http://127.0.0.1:${dport}`) })
	const port = await listen(ide)
	try {
		const r = await fetch(`http://127.0.0.1:${port}/ov/${b64(`http://127.0.0.1:${dport}`)}/v1/status`, { headers: { Authorization: 'Bearer t', Cookie: 'c=1', Origin: 'http://evil' } })
		assert.equal(r.status, 200)
		assert.deepEqual(await r.json(), { site: 'main' })
		assert.equal(r.headers.get('set-cookie'), null)
		assert.equal(seen.url, '/v1/status')
		assert.equal(seen.headers.authorization, 'Bearer t')
		assert.equal(seen.headers.cookie, undefined)
		assert.equal(seen.headers.origin, undefined)
		const down = await fetch(`http://127.0.0.1:${port}/ov/${b64('http://127.0.0.1:1')}/v1/status`)
		assert.equal(down.status, 403)
		const page = await fetch(`http://127.0.0.1:${port}/connections/1`)
		assert.match(await page.text(), /id="root"/)
		assert.match(page.headers.get('content-security-policy'), /frame-ancestors 'none'/)
		assert.equal((await fetch(`http://127.0.0.1:${port}/health`)).status, 200)
	} finally {
		ide.close(); daemon.close()
	}
})

test('desktop mode: only with the token, from the app origin, to this host', async () => {
	const ide = createServer({ targets: '*', desktop: { token: 'tok', appOrigin: 'app://ide' } })
	const port = await listen(ide)
	try {
		const target = `ov/${b64('http://127.0.0.1:1')}/v1/status`
		assert.equal((await fetch(`http://127.0.0.1:${port}/t/tok/${target}`, { headers: { Origin: 'app://ide' } })).status, 502)
		assert.equal((await fetch(`http://127.0.0.1:${port}/${target}`, { headers: { Origin: 'app://ide' } })).status, 403)
		assert.equal((await fetch(`http://127.0.0.1:${port}/t/tok/${target}`, { headers: { Origin: 'http://evil' } })).status, 403)
	} finally {
		ide.close()
	}
})

test('a WebSocket: the token goes in Authorization, only from the page of the IDE', async () => {
	assert.deepEqual(offered(`oversight, oversight.bearer.${b64('s3')}, chat`), { own: true, token: 's3', protocols: ['chat'] })
	let seen
	const service = http.createServer()
	service.on('upgrade', (req, socket) => {
		seen = req
		socket.write('HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSet-Cookie: x=1\r\n\r\n')
		socket.pipe(socket)
	})
	const sport = await listen(service)
	const ide = createServer({ dist: os.tmpdir(), targets: targetsOf(`http://127.0.0.1:${sport}`) })
	const port = await listen(ide)
	const ask = (origin, to = sport) => new Promise((resolve, reject) => {
		const req = http.request({ port, host: '127.0.0.1', path: `/ov/${b64(`http://127.0.0.1:${to}`)}/live`, headers: { Origin: origin, Connection: 'Upgrade', Upgrade: 'websocket', 'Sec-WebSocket-Key': 'a', 'Sec-WebSocket-Version': '13', 'Sec-WebSocket-Protocol': `oversight, oversight.bearer.${b64('s3')}` } })
		req.on('upgrade', (answer, socket) => { socket.once('data', d => { socket.destroy(); resolve({ answer, echo: d.toString() }) }); socket.write('hello') })
		req.on('response', answer => { answer.resume(); resolve({ answer }) })
		req.on('error', reject)
		req.end()
	})
	try {
		const { answer, echo } = await ask(`http://127.0.0.1:${port}`)
		assert.equal(echo, 'hello')
		assert.equal(answer.headers['sec-websocket-protocol'], 'oversight')
		assert.equal(answer.headers['set-cookie'], undefined)
		assert.equal(seen.url, '/live')
		assert.equal(seen.headers.authorization, 'Bearer s3')
		assert.equal(seen.headers['sec-websocket-protocol'], undefined)
		assert.equal((await ask('http://evil')).answer.statusCode, 403)
		assert.equal((await ask(`http://127.0.0.1:${port}`, 1)).answer.statusCode, 403)
	} finally {
		ide.close(); service.close()
	}
})
