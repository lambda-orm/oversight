# oversight

Environment-agnostic supervision for services: topology, live state and federation — driven entirely by configuration.
oversight reads a **scenario** (YAML: the platform where the services run, where their telemetry is, the catalog of
services with their relations, layers and sites) and tells what runs, what is down and why; it controls the
services and reads their telemetry. It knows nothing about the product it supervises, and the services know nothing
about it: what it knows comes from the platform, from the OpenTelemetry the services already emit, and from its
configuration.

| Package | Published as | What it is |
| --- | --- | --- |
| [`packages/oversight`](packages/oversight/README.md) | image [`flaviorita/oversight`](https://hub.docker.com/r/flaviorita/oversight), Linux binaries in GitHub releases `oversight-v<version>` | The daemon and its CLI (Rust): the scenario, the platforms, the use cases, the HTTP API and its [MCP for AI agents](packages/oversight/README.md#mcp-for-ai-agents); runs as a Linux daemon, a container, a Kubernetes pod or a daemon per node ([deploy/](packages/oversight/deploy/README.md)) |
| [`packages/ui`](packages/ui/README.md) | npm `@lambdaorm/oversight-ui` | The UI as standard custom elements (Lit): drop them into any portal |
| [`packages/ide`](packages/ide/README.md) | image [`flaviorita/oversight-ide`](https://hub.docker.com/r/flaviorita/oversight-ide) | The IDE: connects to several oversights and shows them with the UI elements; its backend is its proxy to them |
| [`packages/ide-desktop`](packages/ide-desktop/README.md) | GitHub releases `ide-v<version>` | The IDE as a desktop app (Electron) for Linux, Windows and macOS |

**Status:** stage A0 is built — the scenario (fragments, merge, interpolation, validation), the use cases over a `fake`
platform, `config check`, `status` and a read-only `serve`; the UI shows the status of each service. Docker, the full
API with permissions, the topology view, federation, Kubernetes and the telemetry adapters come next
([docs/OVERSIGHT.md](docs/OVERSIGHT.md) §14).

## Quick start

```bash
# a daemon with the plant example (fake platform: no containers needed) and the IDE next to it
docker network create oversight
docker run -d --name oversight --network oversight \
  -e OVERSIGHT_CONFIG=/usr/share/oversight/examples/plant/scenario-plant.yaml flaviorita/oversight
docker run -d --name oversight-ide --network oversight -p 127.0.0.1:8099:8080 \
  -e OVERSIGHT_IDE_TARGETS=http://oversight:9480 flaviorita/oversight-ide
```

Open http://localhost:8099 and add a connection to `http://oversight:9480`.

## Documentation

- [docs/OVERSIGHT.md](docs/OVERSIGHT.md) — the design: what it is, the scenario, services, topology, telemetry, platforms,
  architecture, operations, the API and its permissions, the UI, the stages.
- [packages/oversight/fragments](packages/oversight/fragments/README.md) — the platform and telemetry stack fragments.
- [lab](lab/README.md) — whole environments in Docker Compose: the Data Gateway over TPC-H, supervised by oversight, with
  dashboards and cases to run. `lgtm` keeps the telemetry in Prometheus, Loki and Tempo; `victoria`, in VictoriaMetrics,
  VictoriaLogs and VictoriaTraces; `elk`, in Elasticsearch; `tig`, in InfluxDB; `sentry` has the errors in GlitchTip.
- [packages/oversight/examples](packages/oversight/examples/README.md) — scenarios for every platform × stack, one site
  and two sites.

## Development

```bash
corepack pnpm install
corepack pnpm dist        # the UI library and the IDE: typecheck, tests, build
corepack pnpm rust:check  # the daemon: fmt, clippy, tests, cargo-deny (cargo, rustup's toolchain)
corepack pnpm --filter @lambdaorm/oversight-ide-desktop run dev   # the desktop app
```

Releases: [DEPLOY.md](DEPLOY.md). Icons: `python3 scripts/icons/make-icons.py`.

## License

[Elastic License 2.0](LICENSE) (ELv2), as λORM: source-available: you may use, modify and redistribute it for free, also in commercial products and in
production, but you may not provide it to third parties as a hosted or managed service. To offer it as a managed
service, contact the author (flaviolrita@proton.me). Everything it includes or links is under permissive licences, except
JointJS (`@joint/core`, MPL-2.0: copyleft per file, used unmodified), which draws the UI's graph. What the IDE bundles:
[THIRD_PARTY_NOTICES.txt](packages/ide/public/THIRD_PARTY_NOTICES.txt). What the daemon does: its
[crates](packages/oversight/THIRD_PARTY_LICENSES.txt) and [logos](packages/oversight/THIRD_PARTY_NOTICES.md); after changing its dependencies,
`python3 scripts/licenses.py`.
