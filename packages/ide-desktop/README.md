# oversight IDE (desktop)

The [oversight IDE](../ide/README.md) as a desktop app for Linux, Windows and macOS, built with
[Electron](https://www.electronjs.org/): the same app (`packages/ide/dist`) and the same proxy
(`packages/ide/server/server.mjs`), inside. Download it from the
[releases `ide-v<version>`](https://github.com/lambda-orm/oversight/releases?q=ide-v&expanded=true).

- **No server to deploy:** the app connects from your machine to each oversight (its port, a VPN, an SSH tunnel or
  `kubectl port-forward`).
- **How it works:** the page is served at `app://ide` (a fixed origin: the connections stay between runs and versions);
  the proxy listens on `127.0.0.1`, on a random port, and takes only the requests of that page with the token of this run.
- **Updates:** Windows and the AppImage update themselves (they download in the background and offer to restart); macOS
  and the `.deb` tell that a new version is out. Help → Check automatically turns it off.
- **Not signed yet:** macOS (Gatekeeper) and Windows (SmartScreen) warn the first time. On macOS: right click → Open, or
  `xattr -dr com.apple.quarantine /Applications/oversight.app`. On Windows: More info → Run anyway.

| OS | Files |
| --- | --- |
| Linux | `oversight-ide-<version>-linux-x86_64.AppImage`, `…-linux-amd64.deb` (and `arm64`) |
| Windows | `oversight-ide-<version>-win-x64.exe`, `…-win-arm64.exe` (installer) |
| macOS | `oversight-ide-<version>-mac-arm64.dmg`, `…-mac-x64.dmg` (and `.zip`) |

## Development

```bash
pnpm --filter @lambdaorm/oversight-ide-desktop run dev          # build the IDE and open the app
pnpm --filter @lambdaorm/oversight-ide-desktop run smoke        # starts, checks its page and its proxy, exits
pnpm --filter @lambdaorm/oversight-ide-desktop run test         # the updater's logic
pnpm --filter @lambdaorm/oversight-ide-desktop run executables -- --linux AppImage deb --x64   # into release/
```

The executables are built by `.github/workflows/ide-desktop.yml` (Linux and Windows) and `ide-desktop-mac.yml` (macOS, that may
come later to the release) ([DEPLOY.md](../../DEPLOY.md)).
