// The latest version of the IDE, from the releases of its repository. No DOM: node --test.
const RELEASES = 'https://api.github.com/repos/lambda-orm/oversight/releases?per_page=30'
const TAG = 'ide-v'

export const IMAGE = 'flaviorita/oversight-ide'
export const REPOSITORY = 'https://github.com/lambda-orm/oversight'
/** The wiki, in the language of the person if it has it */
export const wikiUrl = (lang: string): string => `https://lambda-orm.github.io/oversight-wiki/${lang === 'es' ? 'es/' : ''}`

export interface Release { version: string, url: string }

/** 1.10.0 > 1.9.2; a prerelease (1.1.0-rc.1) is older than its release (as the desktop app compares them) */
export const newer = (a: string, b: string): boolean => {
	const parse = (v: string) => { const [main, pre] = v.replace(/^v/, '').split('-'); return { parts: main.split('.').map(Number), pre } }
	const x = parse(a)
	const y = parse(b)
	for (let i = 0; i < 3; i++) if ((x.parts[i] ?? 0) !== (y.parts[i] ?? 0)) return (x.parts[i] ?? 0) > (y.parts[i] ?? 0)
	if (x.pre && !y.pre) return false
	if (!x.pre && y.pre) return true
	return (x.pre ?? '') > (y.pre ?? '')
}

/** The latest one (its tags are ide-v<version>); undefined, if there is none */
export const latestRelease = async (fetcher: typeof fetch = fetch): Promise<Release | undefined> => {
	const response = await fetcher(RELEASES, { headers: { Accept: 'application/vnd.github+json' } })
	if (!response.ok) throw new Error(`GitHub: ${response.status}`)
	const releases = await response.json() as { tag_name?: string, html_url: string, draft?: boolean, prerelease?: boolean }[]
	const good = releases.filter(r => !r.draft && !r.prerelease && typeof r.tag_name === 'string' && r.tag_name.startsWith(TAG)).map(r => ({ version: r.tag_name!.slice(TAG.length), url: r.html_url }))
	return good.reduce<Release | undefined>((best, r) => !best || newer(r.version, best.version) ? r : best, undefined)
}
