import assert from 'node:assert/strict'
import { test } from 'node:test'
import { boxOf, cellOf, type Grid, gridFor, NODE_H, NODE_W, placesIn, rowsOf, settle, shapeOf, uniform } from '../src/topology-grid.ts'

const counts = { clients: 2, apps: 1, data: 1, observability: 5, supervision: 3 }
const v = (x: number, w: number, y = 0) => ({ x, y, w, direction: 'vertical' as const })
const h = (y: number) => ({ x: 0, y, w: 12, direction: 'horizontal' as const })
const wanted: Grid = { clients: v(0, 4), apps: v(4, 4), data: v(8, 4), observability: h(3), supervision: h(5) }

const overlaps = (grid: Grid, n: Record<string, number>) => {
	const cells = Object.entries(grid).map(([id, c]) => ({ id, ...c, h: shapeOf(c, n[id]).h }))
	return cells.flatMap((a, i) => cells.slice(i + 1).filter(b => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h).map(b => `${a.id}/${b.id}`))
}

test('three vertical groups above and two horizontal ones below stay as they are', () => {
	assert.deepEqual(settle(wanted, counts), wanted)
	assert.equal(rowsOf(wanted, counts), 7)
	// horizontal: side by side; vertical: one under another
	const o = placesIn(wanted.observability, 5)
	assert.ok(o.every(([, y]) => y === o[0][1]) && o[0][0] < o[1][0])
	const c = placesIn(wanted.clients, 2)
	assert.ok(c[0][0] === c[1][0] && c[0][1] < c[1][1])
})

test('the services are inside their group, whatever its size', () => {
	for (const direction of ['horizontal', 'vertical'] as const) for (const w of [2, 3, 5, 12]) for (const height of [undefined, 2, 4, 9]) for (const n of [1, 3, 9, 20]) {
		const cell = cellOf({ x: 0, y: 0, w, h: height, direction })
		const box = boxOf(cell, shapeOf(cell, n).h)
		const places = placesIn(cell, n)
		assert.ok(places.every(([x, y]) => x >= 0 && y >= 30 && x + NODE_W <= box.width && y + NODE_H <= box.height), `${direction} ${w}x${height} ${n}`)
		assert.equal(new Set(places.map(String)).size, n)
	}
})

test('a vertical group with a height given takes more columns before it grows', () => {
	assert.deepEqual(shapeOf({ x: 0, y: 0, w: 6, direction: 'vertical' }, 5), { columns: 1, lines: 5, h: 6 })
	assert.deepEqual(shapeOf({ x: 0, y: 0, w: 6, h: 4, direction: 'vertical' }, 5), { columns: 2, lines: 3, h: 4 })
	assert.equal(shapeOf({ x: 0, y: 0, w: 2, h: 2, direction: 'vertical' }, 5).h, 6)
})

test('the group moved keeps its place, the others go down, no row is left empty', () => {
	const top = settle({ ...wanted, observability: h(0) }, counts, 'observability')
	assert.equal(top.observability.y, 0)
	assert.equal(top.clients.y, 2)
	assert.deepEqual(overlaps(top, counts), [])
	const far = settle({ ...wanted, observability: h(40) }, counts, 'observability')
	assert.deepEqual([far.supervision.y, far.observability.y], [3, 5])
})

test('what is written by hand is kept within the grid; a new group goes at the bottom', () => {
	assert.deepEqual(cellOf({ x: 11, y: -3, w: 40, h: 1 }), { x: 0, y: 0, w: 12, direction: 'horizontal' })
	assert.deepEqual(cellOf({ x: 11, w: 1.2, direction: 'vertical' }), { x: 10, y: 0, w: 2, direction: 'vertical' })
	const grid = gridFor({ clients: v(0, 6), gone: h(0) }, ['clients', 'apps'], counts)
	assert.deepEqual(Object.keys(grid), ['clients', 'apps'])
	assert.equal(grid.apps.y, 3)
})

test('all vertical or all horizontal, with no group over another', () => {
	const many = Object.fromEntries(Array.from({ length: 8 }, (_, i) => [`g${i}`, i + 1]))
	for (const d of ['horizontal', 'vertical'] as const) assert.deepEqual(overlaps(uniform(Object.keys(many), many, d), many), [])
	assert.ok(Object.values(uniform(Object.keys(counts), counts, 'vertical')).every(c => c.y === 0 && c.w === 2))
})
