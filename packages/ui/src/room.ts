// The height that takes an element down to the bottom of the window (a diagram), so that nothing scrolls but it: what is
// under it (what follows it and each one that holds it, also through a shadow root) stays in sight.

const px = (value: string) => parseFloat(value) || 0

/** What holds an element: its slot, its parent or, at the top of a shadow root, its host */
const holderOf = (el: Element): Element | null =>
	el.assignedSlot ?? el.parentElement ?? (el.getRootNode() instanceof ShadowRoot ? (el.getRootNode() as ShadowRoot).host : null)

const beside = (style: CSSStyleDeclaration) =>
	(style.display.includes('flex') && !style.flexDirection.startsWith('column')) || style.display.includes('grid')

const scrolls = (style: CSSStyleDeclaration) => style.overflowY === 'auto' || style.overflowY === 'scroll'

/** From the top of an element, as if nothing were scrolled, to the bottom of the window or of what scrolls it */
export const roomOf = (el: HTMLElement): number => {
	let below = px(getComputedStyle(el).borderTopWidth) + px(getComputedStyle(el).borderBottomWidth)
	let scrolled = 0
	let bottom = window.innerHeight
	for (let at: Element = el, holder = holderOf(at); holder; at = holder, holder = holderOf(at)) {
		const style = getComputedStyle(holder)
		const own = getComputedStyle(at)
		// one next to it (a panel at its side) is not under it
		if (!beside(style)) {
			const gap = style.display.includes('flex') ? px(style.rowGap) : 0
			below += px(own.marginBottom)
			for (let next = at.nextElementSibling; next; next = next.nextElementSibling) {
				const its = getComputedStyle(next)
				if (its.display === 'none' || its.position === 'absolute' || its.position === 'fixed') continue
				below += gap + next.getBoundingClientRect().height + px(its.marginTop) + px(its.marginBottom)
			}
		}
		below += px(style.paddingBottom) + px(style.borderBottomWidth)
		if (scrolls(style)) {
			scrolled = holder.scrollTop
			bottom = Math.min(bottom, holder.getBoundingClientRect().bottom)
			break
		}
		if (holder === document.documentElement) scrolled = window.scrollY
	}
	return Math.floor(bottom - (el.getBoundingClientRect().top + scrolled) - below)
}

/** Keeps `--ov-room` of an element at the room it has, at least `min`; what it returns stops it */
export const followRoom = (el: HTMLElement, min: number): () => void => {
	const update = () => {
		if (!el.getClientRects().length) return
		const next = `${Math.max(min, roomOf(el))}px`
		if (el.style.getPropertyValue('--ov-room') !== next) el.style.setProperty('--ov-room', next)
	}
	update()
	window.addEventListener('resize', update)
	const observer = new ResizeObserver(update)
	for (let at: Element | null = el; at; at = holderOf(at)) observer.observe(at)
	return () => { window.removeEventListener('resize', update); observer.disconnect() }
}
