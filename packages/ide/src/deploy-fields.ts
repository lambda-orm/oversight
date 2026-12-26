// What each deploy tool needs to be reached, without DOM.
import type { DeployTool } from '@lambdaorm/oversight-ui'
import type { TextKey } from './texts.ts'

export interface Field {
	/** Where it is in the settings: `compose.project` */
	path: string
	label: TextKey
	hint: TextKey
	/** What is used when it is empty */
	placeholder: string
	required?: boolean
}

export const FIELDS: Record<string, Field[]> = {
	docker: [
		{ path: 'endpoint', label: 'dockerEndpoint', hint: 'dockerEndpointHint', placeholder: 'unix:///var/run/docker.sock' },
		{ path: 'compose.project', label: 'composeProject', hint: 'composeProjectHint', placeholder: '', required: true }
	],
	kubernetes: [
		{ path: 'kubeconfig', label: 'kubeconfig', hint: 'kubeconfigHint', placeholder: '~/.kube/config' },
		{ path: 'context', label: 'kubeContext', hint: 'kubeContextHint', placeholder: '' },
		{ path: 'namespace', label: 'namespace', hint: 'namespaceHint', placeholder: 'default' }
	]
}

const isMap = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)

export const at = (tool: DeployTool, path: string): string => {
	const value = path.split('.').reduce<unknown>((v, key) => isMap(v) ? v[key] : undefined, tool)
	return value == null ? '' : String(value)
}

/** The same with another value; empty, without it. What the form doesn't show is kept */
export const withValue = (tool: DeployTool, path: string, value: string): DeployTool => {
	const set = (map: Record<string, unknown>, [key, ...rest]: string[]): Record<string, unknown> => {
		const next = { ...map }
		if (rest.length) next[key] = set(isMap(map[key]) ? map[key] : {}, rest)
		else next[key] = value.trim()
		const empty = next[key] === '' || (isMap(next[key]) && !Object.keys(next[key]).length)
		if (empty) delete next[key]
		return next
	}
	return set(tool, path.split('.')) as DeployTool
}

/** Whether something it needs isn't there */
export const missingIn = (tool: DeployTool): boolean => (FIELDS[tool.adapter] ?? []).some(f => f.required && !at(tool, f.path))
