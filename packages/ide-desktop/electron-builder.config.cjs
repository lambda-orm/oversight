// electron-builder for the desktop IDE: the version is the IDE's, the app (packages/ide/dist) and its proxy
// (packages/ide/server/server.mjs) go as resources, the artifacts have fixed names, and the releases are those of this
// repository (ide-v<version>).
const ide = require('../ide/package.json')

module.exports = {
	appId: 'io.github.lambda-orm.oversight-ide',
	productName: 'oversight',
	artifactName: 'oversight-ide-${version}-${os}-${arch}.${ext}',
	extraMetadata: { version: ide.version },
	directories: { output: 'release', buildResources: 'build' },
	files: ['src/**/*', 'package.json'],
	extraResources: [
		{ from: '../ide/dist', to: 'ide' },
		{ from: '../ide/server/server.mjs', to: 'server/server.mjs' }
	],
	linux: {
		target: ['AppImage', 'deb'],
		category: 'Development',
		executableName: 'oversight-ide',
		maintainer: 'lambda-orm (https://github.com/lambda-orm/oversight)',
		synopsis: 'The IDE of oversight: the state of your services',
		icon: 'build/icons',
		syncDesktopName: true
	},
	win: { target: ['nsis'], icon: 'build/icon.ico' },
	nsis: { oneClick: true, perMachine: false },
	mac: { target: ['dmg', 'zip'], category: 'public.app-category.developer-tools', icon: 'build/icon.png' },
	// the updater reads latest*.yml of the latest release of this repository (always the IDE's)
	publish: { provider: 'github', owner: 'lambda-orm', repo: 'oversight', releaseType: 'release' }
}
