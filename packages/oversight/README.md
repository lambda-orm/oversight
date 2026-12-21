# oversight (the daemon)

The daemon and the CLI of oversight in one Rust binary, `oversight`: it loads a **scenario** (YAML), reads the platform
where the services run and tells their state; it will control them (start, stop, restart, scale) and read their
telemetry. The design: [docs/OVERSIGHT.md](../../docs/OVERSIGHT.md). Stage A0 is built (§14.1): the scenario, the use
cases and the `fake` platform; Docker (A1), the full HTTP API with permissions (A2) and the rest come next.

## Use

```text
oversight config check [--config FILE] [--show] [--json]   check a scenario; --show prints it merged, secrets hidden
oversight status [--config FILE] [--json]                  the state of every service (today: the fake platform)
oversight serve [--config FILE] [--listen ADDR]            read-only HTTP: /health/live, /health/ready, /v1/status
oversight health [--listen ADDR]                           exit 0 if serve answers (a healthcheck)
```

`--config` defaults to `$OVERSIGHT_CONFIG`, else `/etc/oversight/config.yaml`; `--listen` to `$OVERSIGHT_LISTEN`, else
`127.0.0.1:9480`. Fragments are looked up next to the scenario, then in `instance.fragmentPath`, then in
`/etc/oversight/fragments`.

`serve` answers only reads: a caller over HTTP may `read`, never control, until A2 brings `auth` (§11). It listens on
loopback; publish it behind your gateway, which puts TLS (§11.3).

### The image

```bash
# your scenario
docker run -v ./scenario.yaml:/etc/oversight/config.yaml:ro -p 127.0.0.1:9480:9480 flaviorita/oversight
# the plant example, on the fake platform
docker run -p 127.0.0.1:9480:9480 -e OVERSIGHT_CONFIG=/usr/share/oversight/examples/plant/scenario-plant.yaml flaviorita/oversight
curl -s http://127.0.0.1:9480/v1/status
```

The image (distroless, non-root, ~40 MB) has the binary, the fragments in `/etc/oversight/fragments` and the examples
in `/usr/share/oversight/examples`. Its healthcheck is `oversight health`.

## Configuration

- [docs/OVERSIGHT.md](../../docs/OVERSIGHT.md) §4–§11: the scenario, services, topology, telemetry, platforms, the API
  and its permissions.
- [fragments/](fragments/README.md): the platform and stack fragments, their `vars` and secrets.
- [examples/](examples/README.md): scenarios for every platform × stack, one site and two sites with stages.

## Development

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo deny check
docker build -t oversight .
```

Crates (one per layer; the graph is the dependency rule): `crates/domain` (the model, pure), `crates/config` (the
scenario), `crates/application` (ports and use cases), `crates/platform-fake`, `crates/oversight` (the binary).
