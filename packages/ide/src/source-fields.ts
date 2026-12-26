// What each kind of source needs to be reached, without DOM.
import type { Source } from '@lambdaorm/oversight-ui'
import type { TextKey } from './texts.ts'

export interface Field {
	/** Where it is in the settings: `compose.project` */
	path: string
	label: TextKey
	hint: TextKey
	/** What is used when it is empty */
	placeholder: string
	required?: boolean
	/** A yes or no, and not a text */
	flag?: boolean
}

export const NAMES: Record<string, string> = { docker: 'Docker', kubernetes: 'Kubernetes', host: 'Host' }

export const FIELDS: Record<string, Field[]> = {
	docker: [
		{ path: 'endpoint', label: 'dockerEndpoint', hint: 'dockerEndpointHint', placeholder: 'unix:///var/run/docker.sock' },
		{ path: 'compose.project', label: 'composeProject', hint: 'composeProjectHint', placeholder: '', required: true }
	],
	kubernetes: [
		{ path: 'kubeconfig', label: 'kubeconfig', hint: 'kubeconfigHint', placeholder: '~/.kube/config' },
		{ path: 'context', label: 'kubeContext', hint: 'kubeContextHint', placeholder: '' },
		{ path: 'namespace', label: 'namespace', hint: 'namespaceHint', placeholder: 'default' }
	],
	host: [
		{ path: 'sudo', label: 'sudo', hint: 'sudoHint', placeholder: '', flag: true }
	]
}

/** The ones that may be in another machine, reached by SSH */
export const REMOTE = new Set(['docker', 'host'])

export const SSH: Field[] = [
	{ path: 'ssh.host', label: 'sshHost', hint: 'sshHostHint', placeholder: '', required: true },
	{ path: 'ssh.port', label: 'sshPort', hint: 'sshPortHint', placeholder: '22' },
	{ path: 'ssh.user', label: 'sshUser', hint: 'sshUserHint', placeholder: '', required: true },
	{ path: 'ssh.key', label: 'sshKey', hint: 'sshKeyHint', placeholder: '/etc/oversight/ssh/id_ed25519' },
	{ path: 'ssh.passphrase', label: 'sshPassphrase', hint: 'sshSecretHint', placeholder: '${SSH_PASSPHRASE}' },
	{ path: 'ssh.password', label: 'sshPassword', hint: 'sshSecretHint', placeholder: '${SSH_PASSWORD}' },
	{ path: 'ssh.fingerprint', label: 'sshFingerprint', hint: 'sshFingerprintHint', placeholder: 'SHA256:…' }
]

const isMap = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)

const valueAt = (source: Source, path: string) => path.split('.').reduce<unknown>((v, key) => isMap(v) ? v[key] : undefined, source)

export const at = (source: Source, path: string): string => {
	const value = valueAt(source, path)
	return value == null ? '' : String(value)
}

/** The same with another value; empty or false, without it. What the form doesn't show is kept */
export const withValue = (source: Source, path: string, value: string | boolean): Source => {
	const set = (map: Record<string, unknown>, [key, ...rest]: string[]): Record<string, unknown> => {
		const next = { ...map }
		if (rest.length) next[key] = set(isMap(map[key]) ? map[key] : {}, rest)
		else next[key] = typeof value === 'string' ? value.trim() : value
		const empty = next[key] === '' || next[key] === false || (isMap(next[key]) && !Object.keys(next[key]).length)
		if (empty) delete next[key]
		return next
	}
	return set(source, path.split('.')) as Source
}

/** Whether it is in another machine */
export const isRemote = (source: Source): boolean => REMOTE.has(source.adapter) && source.ssh !== undefined

/** The same in another machine, or in the one oversight runs in */
export const withRemote = (source: Source, remote: boolean, ssh: unknown = {}): Source => {
	const { ssh: _, ...rest } = source
	return remote ? { ...rest, ssh } as Source : rest as Source
}

export const fieldsOf = (source: Source): Field[] => [...isRemote(source) ? SSH : [], ...FIELDS[source.adapter] ?? []]

/** Whether something it needs isn't there */
export const missingIn = (source: Source): boolean => fieldsOf(source).some(f => f.required && !at(source, f.path)) ||
	(isRemote(source) && !at(source, 'ssh.key') && !at(source, 'ssh.password'))
