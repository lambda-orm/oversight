import assert from 'node:assert/strict'
import { test } from 'node:test'
import { base64url, viaProxy } from '../src/proxy.ts'

test('a daemon URL goes in the path, base64url, without its trailing slash', () => {
	const u = viaProxy('http://oversight:9480/', 'http://ide.local/app/')
	assert.equal(u, `http://ide.local/app/ov/${base64url('http://oversight:9480')}`)
	assert.equal(Buffer.from(u.split('/ov/')[1], 'base64url').toString(), 'http://oversight:9480')
})

test('the desktop app gives the base of its own proxy', () => {
	;(globalThis as { oversightDesktop?: { proxyBase: string } }).oversightDesktop = { proxyBase: 'http://127.0.0.1:5555/t/abc/' }
	assert.ok(viaProxy('https://x.example/sv', 'http://ignored/').startsWith('http://127.0.0.1:5555/t/abc/ov/'))
	delete (globalThis as { oversightDesktop?: unknown }).oversightDesktop
})

test('only http(s)', () => {
	assert.throws(() => viaProxy('ftp://x', 'http://ide/'))
})
