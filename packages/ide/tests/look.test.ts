import assert from 'node:assert/strict'
import { test } from 'node:test'
import { latestRelease, newer, wikiUrl } from '../src/releases.ts'
import { contrast, themeOf, THEMES, variablesOf } from '../src/themes.ts'

test('the theme is the chosen one, or light or dark as the system', () => {
	assert.equal(themeOf('nord', false).id, 'nord')
	assert.deepEqual([themeOf('system', true).id, themeOf('system', false).id, themeOf('gone', true).id], ['dark', 'light', 'dark'])
})

test('what is written is read, in every theme', () => {
	for (const theme of THEMES) {
		const v = variablesOf(theme)
		for (const [over, under] of [['--ov-fg', '--ov-bg'], ['--ov-fg', '--side'], ['--ov-on-accent', '--ov-accent']]) assert.ok(contrast(v[over], v[under]) >= 4.5, `${theme.id}: ${over} over ${under}: ${contrast(v[over], v[under]).toFixed(1)}`)
	}
})

const answer = (body: unknown, status = 200) => (async () => new Response(JSON.stringify(body), { status })) as typeof fetch

test('the latest version is the greatest one of the IDE', async () => {
	assert.deepEqual([newer('1.10.0', '1.9.2'), newer('1.1.0-rc.1', '1.1.0'), newer('1.1.0', '1.1.0')], [true, false, false])
	const release = (tag_name: string, more = {}) => ({ tag_name, html_url: `u/${tag_name}`, ...more })
	const found = await latestRelease(answer([release('v0.10.0'), release('ide-v0.6.0'), release('ide-v0.7.0'), release('ide-v0.9.0', { draft: true }), release('ide-v0.8.0-rc.1', { prerelease: true })]))
	assert.deepEqual(found, { version: '0.7.0', url: 'u/ide-v0.7.0' })
	assert.equal(await latestRelease(answer([])), undefined)
	await assert.rejects(latestRelease(answer({}, 403)), /403/)
})

test('the wiki, in its language', () => {
	assert.deepEqual([wikiUrl('es').endsWith('/es/'), wikiUrl('en').endsWith('/oversight-wiki/')], [true, true])
})
