# Releases

Each piece has its own version and its own workflow; a version is published when it reaches `main` and is not out yet.

| Piece | Version in | Workflow | Published as | Tag |
| --- | --- | --- | --- | --- |
| The daemon | `packages/oversight/Cargo.toml` (`[workspace.package] version`) | `.github/workflows/oversight-image.yml` | `flaviorita/oversight:<version>` (+ `latest` unless a prerelease), amd64 + arm64; GitHub release `oversight-v<version>` with the Linux binaries (amd64, arm64), `SHA256SUMS` and the systemd unit | `oversight-v<version>` |
| The IDE (web) | `packages/ide/package.json` | `.github/workflows/ide-image.yml` | `flaviorita/oversight-ide:<version>` (+ `latest`), amd64 + arm64 | `ide-v<version>` |
| The IDE (desktop) | the IDE's version | `.github/workflows/ide-desktop.yml` (Linux, Windows) and `ide-desktop-mac.yml` (macOS) | GitHub release `ide-v<version>`: AppImage, deb, NSIS installer, dmg, zip; x64 + arm64 | `ide-v<version>` |
| The UI library | `packages/ui/package.json` | `.github/workflows/ui-npm.yml` | npm `@lambdaorm/oversight-ui` (dist-tag `next` for a prerelease), with provenance | `ui-v<version>` |

## How to release

1. On a branch `release/<piece>-<version>`: bump the version and add its entry to the piece's `CHANGELOG.md`
   (`### <version>` and what changed: the desktop release takes its notes from `packages/ide/CHANGELOG.md`).
2. Merge to `main`. The workflow builds, tests (the image must answer its healthcheck and serve; each desktop executable
   must pass `--smoke-test` on a runner of its OS and architecture) and publishes.
   macOS goes apart: Linux and Windows are published without waiting for it, and its files are added to the release later. If
   GitHub had no macOS runner, "Re-run failed jobs" in `IDE desktop (macOS)`.
3. A version already published is skipped; `workflow_dispatch` with `force` publishes it again.

## Secrets

- `DOCKERHUB_TOKEN`: a Docker Hub access token (Read & Write) of the user `flaviorita`, for both images.
- `NPM_TOKEN`: an npm token that may publish in the `@lambdaorm` scope (automation, or granular with that scope), for the UI
  library. Without it the workflow publishes nothing and says so.
- The desktop release and the daemon's release use the workflow's own `GITHUB_TOKEN`.

The desktop executables are not signed yet (macOS Gatekeeper and Windows SmartScreen warn the first time:
`packages/ide-desktop/README.md`).

## By hand

```bash
docker build -t flaviorita/oversight:<version> packages/oversight
corepack pnpm dist && docker build -t flaviorita/oversight-ide:<version> packages/ide
corepack pnpm --filter @lambdaorm/oversight-ide-desktop run executables -- --linux AppImage deb --x64
```
