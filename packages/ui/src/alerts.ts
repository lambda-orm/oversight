// The alerts of some services, without DOM: which ones are shown and since when they fire.
import type { Alert } from './types.ts'

/** The ones of these services, and the ones that aren't known to be of any: these last matter whatever is looked at */
export const alertsOf = (alerts: Alert[], ids?: ReadonlySet<string>): { own: Alert[], loose: Alert[] } => ({
	own: alerts.filter(a => a.serviceId && (!ids || ids.has(a.serviceId))),
	loose: alerts.filter(a => !a.serviceId)
})

/** How long since a moment, in its two largest units: `3 d 4 h`, `12 min`, `40 s`; nothing, if it isn't one */
export const elapsed = (since: string, now = Date.now()): string => {
	const from = Date.parse(since)
	if (!Number.isFinite(from)) return ''
	const secs = Math.max(0, Math.round((now - from) / 1000))
	if (secs < 60) return `${secs} s`
	const min = Math.floor(secs / 60)
	if (min < 60) return `${min} min`
	const h = Math.floor(min / 60)
	if (h < 24) return min % 60 ? `${h} h ${min % 60} min` : `${h} h`
	return h % 24 ? `${Math.floor(h / 24)} d ${h % 24} h` : `${Math.floor(h / 24)} d`
}
