// Where the groups (the layers) of the graph go: a grid of 12 columns and as many rows as they need (no DOM; tested with
// node --test). Each group has its column, its row, its width, its height — or the one its services need — and how its
// services go inside: horizontal (side by side, on to the next line) or vertical (one under another, on to the next
// column when the height given isn't enough). Two groups never overlap: the one that is moved stays and the rest go down.
export const COLUMNS = 12
export const COLUMN_W = 142
export const ROW_H = 82
export const MIN_W = 2
export const MIN_H = 2
export const NODE_W = 196
export const NODE_H = 56
export const HEAD = 34
export const PAD = 16
const GAP_X = 56
const GAP_Y = 40
const GAP_NODES = 22
/** How many services a vertical group puts one under another before it takes another column, without a height given */
const PER_COLUMN = 8
/** Under everything: `settle` takes the empty rows out */
const BOTTOM = 100_000

export type GroupDirection = 'horizontal' | 'vertical'

/** A group's place: x and w in columns (0-11, 2-12), y and h in rows; without h, the height its services need */
export interface GroupCell { x: number, y: number, w: number, h?: number, direction: GroupDirection }
export type Grid = Record<string, GroupCell>

const linesIn = (h: number) => Math.max(1, Math.floor((h * ROW_H - GAP_Y - HEAD - 2 * PAD + GAP_NODES) / (NODE_H + GAP_NODES)))
const rowsFor = (lines: number) => Math.max(MIN_H, Math.ceil((GAP_Y + HEAD + 2 * PAD + lines * (NODE_H + GAP_NODES) - GAP_NODES) / ROW_H))

/** How a group's services go: in how many columns and lines, and the rows of the grid it takes */
export const shapeOf = (cell: GroupCell, count: number) => {
	const fit = Math.max(1, Math.floor((cell.w * COLUMN_W - GAP_X - 2 * PAD + GAP_NODES) / (NODE_W + GAP_NODES)))
	const n = Math.max(1, count)
	const columns = cell.direction === 'horizontal' ? Math.min(fit, n) : Math.min(fit, Math.ceil(n / (cell.h ? linesIn(cell.h) : PER_COLUMN)))
	const lines = Math.ceil(n / columns)
	return { columns, lines, h: Math.max(cell.h ?? MIN_H, rowsFor(lines)) }
}

/** A group's box on the drawing, given the rows it takes */
export const boxOf = (cell: GroupCell, h: number) => ({
	x: cell.x * COLUMN_W + GAP_X / 2, y: cell.y * ROW_H + GAP_Y / 2, width: cell.w * COLUMN_W - GAP_X, height: h * ROW_H - GAP_Y
})

/** Where each of a group's services goes, from the corner of its box */
export const placesIn = (cell: GroupCell, count: number): [number, number][] => {
	const { columns, lines, h } = shapeOf(cell, count)
	const box = boxOf(cell, h)
	const slot = (box.width - 2 * PAD) / columns
	const used = lines * (NODE_H + GAP_NODES) - GAP_NODES
	const top = HEAD + PAD + (box.height - HEAD - 2 * PAD - used) / 2
	return Array.from({ length: count }, (_, i) => {
		const [column, line] = cell.direction === 'horizontal' ? [i % columns, Math.floor(i / columns)] : [Math.floor(i / lines), i % lines]
		return [Math.round(PAD + slot * column + (slot - NODE_W) / 2), Math.round(top + line * (NODE_H + GAP_NODES))]
	})
}

const whole = (value: unknown, otherwise: number) => typeof value === 'number' && Number.isFinite(value) ? Math.round(value) : otherwise
const between = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))

/** A cell within the grid, whatever was written by hand */
export const cellOf = (raw: Partial<GroupCell> | null | undefined): GroupCell => {
	const w = between(whole(raw?.w, COLUMNS), MIN_W, COLUMNS)
	const h = whole(raw?.h, 0)
	return {
		x: between(whole(raw?.x, 0), 0, COLUMNS - w),
		y: Math.max(0, whole(raw?.y, 0)),
		w,
		...(h >= MIN_H ? { h } : {}),
		direction: raw?.direction === 'vertical' ? 'vertical' : 'horizontal'
	}
}

/** No group over another and no row empty: `first` (the one being moved) keeps its place and the others go down */
export const settle = (grid: Grid, counts: Record<string, number>, first?: string): Grid => {
	const cells = Object.entries(grid).map(([id, c]) => ({ id, c: cellOf(c) }))
	const order = [...cells].sort((a, b) => Number(b.id === first) - Number(a.id === first) || a.c.y - b.c.y || a.c.x - b.c.x)
	const placed: { id: string, c: GroupCell, h: number }[] = []
	for (const { id, c } of order) {
		const h = shapeOf(c, counts[id] ?? 0).h
		let y = c.y
		for (;;) {
			const hit = placed.filter(p => c.x < p.c.x + p.c.w && p.c.x < c.x + c.w && y < p.c.y + p.h && p.c.y < y + h)
			if (!hit.length) break
			y = Math.max(...hit.map(p => p.c.y + p.h))
		}
		placed.push({ id, c: { ...c, y }, h })
	}
	// the empty rows go: sweep down, keeping how many there were above each group
	let end = 0
	let empty = 0
	const y = new Map<string, number>()
	for (const p of [...placed].sort((a, b) => a.c.y - b.c.y)) {
		if (p.c.y > end) empty += p.c.y - end
		y.set(p.id, p.c.y - empty)
		end = Math.max(end, p.c.y + p.h)
	}
	return Object.fromEntries(cells.map(({ id }) => [id, { ...placed.find(p => p.id === id)!.c, y: y.get(id)! }]))
}

/** Every group vertical, side by side (six at most in a row), or horizontal, one under another */
export const uniform = (ids: string[], counts: Record<string, number>, direction: GroupDirection): Grid => {
	const perRow = direction === 'horizontal' ? 1 : between(ids.length, 1, COLUMNS / MIN_W)
	const w = Math.floor(COLUMNS / perRow)
	return settle(Object.fromEntries(ids.map((id, i) => [id, { x: (i % perRow) * w, y: Math.floor(i / perRow) * 1000, w, direction }])), counts)
}

/** A saved grid for the groups there are now: the ones it doesn't know go at the bottom, the ones that are gone don't count */
export const gridFor = (saved: Record<string, Partial<GroupCell>>, ids: string[], counts: Record<string, number>): Grid =>
	settle(Object.fromEntries(ids.map((id, i) => [id, cellOf(saved[id] ?? { y: BOTTOM + i * 1000 })])), counts)

/** The rows a grid takes */
export const rowsOf = (grid: Grid, counts: Record<string, number>) =>
	Math.max(0, ...Object.entries(grid).map(([id, c]) => c.y + shapeOf(c, counts[id] ?? 0).h))
