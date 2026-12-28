# oversight (the daemon)

The daemon and the CLI of oversight in one Rust binary, `oversight`: it loads a **scenario** (YAML), reads the platform
where the services run and tells their state; it will control them (start, stop, restart, scale) and read their
telemetry. The design: [docs/OVERSIGHT.md](../../docs/OVERSIGHT.md). Stage A0 is built (§14.1): the scenario, the use
cases and the `fake` platform; Docker (A1), the full HTTP API with permissions (A2) and the rest come next.

## Use

```text
oversight config check [--config FILE] [--show] [--json]
                                                           check a scenario; --show prints it merged, secrets hidden
oversight status [--config FILE] [--json]   the state of every service (platforms fake and docker)
oversight serve [--config FILE] [--listen ADDR] [--state DIR] [--mcp MODE] [--read-only]
                                                           the HTTP API (below)
oversight ops serve [--config FILE] [--listen ADDR]
                                                           the telemetry API: logs, metrics and traces from the scenario's
                                                           backends (runs the binary oversight-ops, next to this one)
oversight health [--listen ADDR]                           exit 0 if serve answers (a healthcheck)
```

`--config` defaults to `$OVERSIGHT_CONFIG`, else `/etc/oversight/config.yaml`; `--listen` to `$OVERSIGHT_LISTEN`, else
`127.0.0.1:9480`. Fragments are looked up next to the scenario, then in `instance.fragmentPath`, then in
`/etc/oversight/fragments`.

`serve` answers `/health/live`, `/health/ready`, `/v1/whoami`, `/v1/status`, `/v1/hosts`, `/v1/services/{id}`,
`/v1/services/{id}/logs?tail=N`, `/v1/services/{id}/stats`, `/v1/stats`, `/v1/topology`, `/v1/views` (and `?view=` in the status, the stats and the topology) and `POST /v1/services/{id}/{start|stop|restart}` (ids `<site>/<name>`, `%2F` or as is). What
a caller may do comes from the scenario's `auth` (§11.2): `token`, `jwt` (JWKS; `jwksHost: issuer` when the issuer is reached
on an internal address) or `none`; with no credentials it only reads, and a credential that can't be verified is refused.
Every action is audited on stderr. `--state` (`$OVERSIGHT_STATE`) keeps the desired state. It listens on loopback; publish it
behind your gateway, which puts TLS (§11.3). How to run it as a Linux daemon, a container, a Kubernetes pod or a daemon per
node: [deploy/](deploy/README.md).

`ops serve` is the telemetry half (docs/OVERSIGHT.md §3, §7): the same image and scenario, no platform and no socket — run it
apart, unprivileged, next to the backends (`$OVERSIGHT_OPS_LISTEN`, default `127.0.0.1:9481`). It answers `/v1/telemetry`,
`/v1/services/{id}/logs?since=SECS&limit=N&contains=TEXT` and `/v1/services/{id}/metrics[/{preset}]?range=SECS` from the
scenario's `observability` sources (`loki`, `prometheus`, `tempo`, `victorialogs`, `victoriametrics`, `victoriatraces`, `elasticsearch` and `influxdb`, by
λORM), each service found by its
OpenTelemetry `service.name`; permission `telemetry`. Its healthcheck: `oversight health --listen 127.0.0.1:9481`.

### MCP, for AI agents

What the API does, an agent does by the [Model Context Protocol](https://modelcontextprotocol.io): both processes answer it at
`/mcp`, with the same credentials and permissions. Each is a server of its own:

```bash
claude mcp add --transport http oversight http://127.0.0.1:9480/mcp --header "Authorization: Bearer $TOKEN"
claude mcp add --transport http oversight-ops http://127.0.0.1:9481/mcp --header "Authorization: Bearer $TOKEN"
```

`oversight` has the state, the topology, start, stop and restart; `oversight-ops`, the logs, metrics and traces. Begin with the
prompt `start` of each one. **An agent with `control` can stop services**: give it a credential of its own, with only `read`,
`logs` and `telemetry` if it is to look, or start `serve` with `--mcp read`. Every tool, resource and prompt:
[docs/OVERSIGHT.md](../../docs/OVERSIGHT.md) §11.5.

### The image

```bash
# your scenario
docker run -v ./scenario.yaml:/etc/oversight/config.yaml:ro -p 127.0.0.1:9480:9480 flaviorita/oversight
# the plant example, on the fake platform
docker run -p 127.0.0.1:9480:9480 -e OVERSIGHT_CONFIG=/usr/share/oversight/examples/plant/scenario-plant.yaml flaviorita/oversight
curl -s http://127.0.0.1:9480/v1/status
```

The image (distroless, non-root, ~83 MB) has the binaries `oversight` and `oversight-ops`, the fragments in `/etc/oversight/fragments` and the examples
in `/usr/share/oversight/examples`. Its healthcheck is `oversight health`.

## Configuration

Everything is defined in YAML: the **domain** (the services and how they relate), the **application** (nothing yet) and the
**infrastructure**, with two sides. **`in`**, who looks: the **views**, each in a file of its own, with what is seen, in which layers, how it is drawn and
what each **role** sees of each service (its logs, metrics, traces, alerts, what it uses). **`out`**, what oversight reaches: the **sources** where the
services run (docker, kubernetes or a host, here or by SSH), the **stages**, each with some of the sources, and the **observability**, where their
logs, metrics and traces are.

```yaml
version: 1
include: [stacks/victoria.yaml]      # the observability, from a fragment
instance: { name: shop, site: main }
domain:
  services:
    - { name: orders, group: back, criticality: N1, relations: [{ to: database, required: true }] }
    - { name: database, group: data }
infrastructure:
  in:
    views:
      - { name: default, file: views/default.yaml }
  out:
    sources:
      - { name: local, adapter: docker, compose: { project: shop } }
      - { name: node1, file: sources/node1.yaml }   # a host by SSH, whose units are the services its mapping names
    stages:
      - { name: default, sources: [local] }
      - { name: production, sources: [node1] }
```

```yaml
# views/default.yaml
name: default
layers:
  - { name: services, title: Services, services: [{ group: back }] }
  - { name: data, title: Data, services: [database] }
roles:                               # without them, whoever may read sees everything
  - name: support
    see: [logs, metrics]
    services: [orders, { name: database, see: [metrics] }]
```

One oversight serves every stage at once: `/v1/…` is the default one, and `/stages/production/v1/…` another. In a file of its own, a
source is tried and saved from the IDE, with permission `admin`; oversight has to be able to write it. Of kubernetes, this version only
tries the connection.

§4.9 (the definition) and §6.8 (the views) of the design have every key.

- [docs/OVERSIGHT.md](../../docs/OVERSIGHT.md) §4–§11: the scenario, services, topology, telemetry, platforms, the API
  and its permissions.
- [fragments/](fragments/README.md): the platform and stack fragments, their `vars` and secrets.
- [examples/](examples/README.md): scenarios for every platform × stack, one site and two sites.

## Development

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo deny check
docker build -t oversight .
```

Crates (one per layer; the graph is the dependency rule): `crates/domain` (the model, pure), `crates/config` (the
scenario), `crates/application` (ports and use cases), `crates/platform-*` (its adapters), `crates/ssh` (the way to another machine), `crates/oversight` (the binary).
