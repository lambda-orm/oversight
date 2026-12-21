# Changelog

### 0.3.0 (2026-12-21)

- `oversight ops serve`: the services' telemetry from the scenario's backends, without a platform (permission
  `telemetry`): `/v1/telemetry`, `/v1/services/{id}/logs`, `/v1/services/{id}/metrics[/{preset}]`. Adapters `loki`,
  `prometheus` and `victoriametrics` (crate `oversight-telemetry`); the service's OpenTelemetry identity and `fields`.
- `serve`: `/v1/services/{id}/stats` and `/v1/stats` (what the running instances use now); `docker` and `fake` read them.
- `oversight-http`: the HTTP client shared by the platforms and the telemetry adapters (headers, timeout).

### 0.2.0 (2026-12-21)

- The `docker` platform (`oversight-platform-docker`): a compose project's containers as workloads, their health and
  restarts, start/stop/restart, hosts and logs over the Engine API (socket or TCP; API version asked of the engine).
- `serve`: `/v1/whoami`, `/v1/hosts`, `/v1/services/{id}`, `/v1/services/{id}/logs`, `POST /v1/services/{id}/{start|stop|restart}`
  audited; `--state DIR` (`OVERSIGHT_STATE`); four workers.
- `auth`: `token`, `jwt` (JWKS, `jwksHost`, claim rules) and `none`; fail closed.
- What would change nothing (start what runs, stop what is stopped) is no longer offered as a capability.
- `deploy/`: systemd, compose, Kubernetes Deployment and DaemonSet; the release carries the Linux binaries.

### 0.1.0 (2026-12-21)

First version: `config check`, `status` and a read-only `serve` (`/health/live`, `/health/ready`, `/v1/status`) over the
`fake` platform; the scenario (fragments, merge, interpolation, validation); the use cases; `oversight health` for the
image's healthcheck. Stage A0 of docs/OVERSIGHT.md.
