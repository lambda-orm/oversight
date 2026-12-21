// The default colour of each state (a portal overrides them with --ov-<state>).
import type { State } from './types.ts'

export const COLORS: Record<State, string> = {
	running: '#2e9b5e', starting: '#2f6fde', degraded: '#d99a1e', blocked: '#d64545', stopped: '#8a96a3', missing: '#a35bd6', unknown: '#b8c0c9'
}
