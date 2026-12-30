# Changelog

### 0.11.1 (2026-12-30)

- **Third-party licences**: the image has them in `/usr/share/doc/oversight` and the release next to its binaries: `LICENSE`, `THIRD_PARTY_LICENSES.txt` (the
  crates) and `THIRD_PARTY_NOTICES.md` (the origin of each logo).
- **Known services**: a neutral icon instead of the logo where it can't be distributed with oversight or its licence couldn't be confirmed: AdGuard Home, EMQX,
  Forgejo, Garage, GLPI, Jenkins, Kibana, Loki, n8n, OpenBao, SonarQube, Tempo, Zabbix and Zammad. The logos of Nexus and VictoriaMetrics are others.
- **Security**: tiny_http 0.12.2, which fixes the injection of headers ([RUSTSEC-2026-0729](https://rustsec.org/advisories/RUSTSEC-2026-0729)) and the
  smuggling of requests ([RUSTSEC-2026-0730](https://rustsec.org/advisories/RUSTSEC-2026-0730)).

### 0.11.0 (2026-12-28)

- **The definition by `domain`, `application` and `infrastructure`**, and the infrastructure by its two sides: **`in`**, who looks (`views`, with their roles),
  and **`out`**, what oversight reaches (`sources`, `stages`, `observability`, `mappings`, `networks`, `volumeMappings`, `placement`). Nothing goes in
  `application` yet. What was straight in `infrastructure` is still read, and a file written so stays so when a thing of it is changed
  (docs/OVERSIGHT.md §4.9).
- **What a role sees of each service**: `see`, in a role or in some of its `services`, with `logs`, `metrics`, `traces`, `alerts` and `resources` (what it uses
  now). Without it, everything, as before; the rest answers `403`, in HTTP and in the MCP, and isn't in the lists. A service tells it in `sees`. Looking as a
  role (`?view=&role=`) narrows it too, also in `GET /v1/services/{id}` (docs/OVERSIGHT.md §6.8).

### 0.10.1 (2026-12-27)

- **Known services**: 44 more have their logo (PostgreSQL, MySQL, Redis, Kafka, MongoDB, NGINX…), 125 of 168.

### 0.10.0 (2026-12-27)

- **The definition can be changed one thing at a time**: services, volumes, nodes, layers, sites, sources, stages, observability, mappings, networks, views,
  order, defaults, placement and variables. `GET /v1/config/definition`, `GET|PUT|DELETE …/{section}/{name}`, `POST /v1/config/yaml`, and the MCP's
  `definition_items`, `definition_item_get`, `definition_item_save` and `definition_item_delete`. Only what changes is written, the comments are kept, and
  what can't be loaded isn't saved. It needs `admin` in every stage (docs/OVERSIGHT.md §4.10).
- `ops serve` reads the definition again when it changes, without a restart.
- **Known services**: 168 services people commonly run, in 17 categories, with their ports, protocols, licence, site, health path and, for 81, their logo.
  `GET /v1/known-services[/{name}?as=…]` and the MCP's `known_services_list` and `known_service_get` give what the scenario writes for one of them
  (crate `oversight-known`, docs/OVERSIGHT.md §5.4).
- **Roles in the views**: `roles` of a view says which of its services each one sees, and `roles: [view.role]` of a credential, or of a rule of it, limits it
  to that everywhere: API, telemetry and MCP. `?view=…&role=…` looks as one of them. `whoami` tells them (docs/OVERSIGHT.md §6.8, §11.2).
- **The links to the tools**: where Grafana, VMUI, Jaeger, Kibana, OpenSearch Dashboards, OpenObserve, SigNoz or any other by a template (`web`) show the
  metrics, the logs and the traces of a service, or a trace. `GET /v1/services/{id}/links` and `GET /v1/traces/{id}/links` of `ops serve`, and the MCP's
  `links_get` (docs/OVERSIGHT.md §7.7).
- `vmui` has also the pages of VictoriaLogs (`logs`) and of VictoriaTraces (`traces`): `victorialogs-ui`, that did nothing, is gone.
- The fragments: `victorialogsUiUrl`, `victoriatracesUiUrl`, `openobserveUiUrl`, `signozUiUrl`, and the data views of Kibana and of OpenSearch Dashboards
  (`logsView`, `metricsView`, `tracesView`). `range` of Grafana's `ui`, that did nothing, is gone.

### 0.9.0 (2026-12-27)

- **The alerts that fire now**, each with its service: `observability.alerts`, a signal more, and `GET /v1/alerts[?services=a,b]` of `ops serve` and the
  MCP's `alerts_list`. The adapter **`alertmanager`** reads Alertmanager and Grafana (docs/OVERSIGHT.md §7.6).
- **`signoz`**: logs, traces and alerts; its metrics, by `prometheus`.
- **`netdata`**: the metrics of the hosts and of the containers, and the alerts. **`zabbix`**: the metrics of the hosts, and the alerts.
- The fragments **`alerts/`** (`alertmanager`, `grafana`, `netdata`, `zabbix`), next to any stack, and the stacks `signoz`, `netdata` and `zabbix`.
- **`openobserve`**: logs and traces; its metrics, by `prometheus`. **`quickwit`** and **`greptimedb`**: logs.
- The fragments **`openobserve`** and **`quickwit`**, and the logs in `greptimedb`.
- OpenSearch needs no pipeline nor template before its first document: `fragments/setup/opensearch` is gone.
- λORM 0.3.3, that reads OpenObserve, Quickwit and GreptimeDB.
- `influxdb`: a service with `service.namespace` has its logs and its traces; there were none.

### 0.8.0 (2026-12-26)

- **`jaeger`**: the traces of Jaeger, GreptimeDB and Quickwit, by the API of Jaeger, the classic one or v3 (docs/OVERSIGHT.md §7.3).
- **`opensearch`**: the logs and the traces the Collector's `opensearch` exporter writes. OpenSearch needs the pipeline and the template of
  `fragments/setup/opensearch` before the first document. The fragment `opensearch` is written again: its metrics are of Prometheus, and its
  credential is `opensearchUser` and `opensearchPassword` (it was `OPENSEARCH_AUTH`).
- The fragment **`greptimedb`**: metrics and traces.
- **Breaking: `infrastructure.sources` are where the services run**, each with its adapter (docker, kubernetes, host) and the `mapping` that
  says which services it has and what it calls them. They take the place of `platforms`; where the telemetry is, that was in `sources`, is
  `observability`, one store by signal (`logs`, `metrics`, `traces`, `errors`, `ui`). A **stage** is a list of sources, with its
  `observability` and its `vars`; which group runs on which site is `placement`. A file of 0.7.0 is refused with what to write
  instead (docs/OVERSIGHT.md §4.9, §6.4).
- **A stage mixes sources**: some services in a docker, others on a host and others in another machine. A service may be in several at once.
  One that no source of the stage has isn't a failure (`inStage` in `/v1/status`), and `sources` says where each one runs.
- **Every stage is served at once**: `/stages/{stage}/v1/…` and `/stages/{stage}/mcp`, also in `ops serve`; `GET /v1/stages`; `stages` in a
  credential, what it may do in each one. `--stage` is of `status` and `config check`, that looks at all of them; `serve --stage` and
  `OVERSIGHT_STAGE` are gone.
- **`host`: a machine as a platform**, with its systemd units: state, start, stop, restart, logs, use.
- **`ssh`: docker and hosts of another machine**, with a key or a password, and only if the machine is known.
- **A source in a file of its own** (`{ name, file }`) is tried and saved by the API and the MCP, with permission `admin` in every stage:
  `/v1/config/sources`; `stages_list`, `source_list`, `source_get`, `source_test`, `source_save`. It takes effect without a restart, and
  keeps its variables as written.
- **Kubernetes: the connection can be tried**, by a kubeconfig. It can't be supervised with yet.
- **The traces between services**: `GET /v1/traces?services=a,b` of `ops serve` and the MCP's `traces_between`: who calls whom, how many times,
  how long and with how many errors. A database that sends no spans is seen by the calls to it. `GET /v1/traces/{id}` has it too
  (docs/OVERSIGHT.md §7.4).
- `GET /v1/telemetry/{signal}/{name}/test` of `ops serve`, and `telemetry_test`: whether a store answers.
- **Volumes and networks**: `domain.volumes`, and in a service the `volumes` it uses; `infrastructure.volumeMappings`, what each one is on the
  platform; `infrastructure.networks`, which services belong to each one. In `/v1/status`, `volumes` and
  `networks` of each service.
- `GET /v1/definition` and the MCP's `definition_get`: the stage, its sources, the observability, the networks and the volumes, without credentials.
- `endpoints` of a service: `protocol` and `docs`, so the IDE opens it.
- `/v1/status`: a service's `description` in all its languages, instead of only in English, and `layerName`, what its layer is called.
- **What a service is**: `repositoryUrl`, `siteUrl`, `wikiUrl`, `license` (`name`, `url`) and `protocols`, next to its `tags`; all optional. They are in
  `/v1/status`, `/v1/services/{id}` and the MCP. Without `protocols`, the ones of its ports (docs/OVERSIGHT.md §5.1).
- **The layers are of each view**: `layers` in its file, each one with its services. The domain is left with the services and how they
  relate. What 0.7.0 called `groups` in a view is still read, and so are the layers of the scenario (docs/OVERSIGHT.md §6.8).
- A scenario that declares no layers has one for each `group` of its services, instead of drawing them all without one.
- **There is always a `default` view**, used when no other is asked for: without one called so, it is everything by its layers (it was
  `layers`, that still answers).

### 0.7.0 (2026-12-26)

- **The whole definition in YAML, by `domain` and `infrastructure`**, as λORM's schema: the services and how they relate; and the
  platforms, the telemetry's `sources` with their `mappings`, the `stages` and the `views` (docs/OVERSIGHT.md §4.9). The
  sections there were still load, and a file of one form includes files of the other.
- **Stages**: each one is a configuration of the same services: its sources (the first of each signal is the default), platform,
  services and `vars`. `--stage` or `OVERSIGHT_STAGE` picks it; without them, the first one. Sources whose metrics are called in
  different ways can be together in one.
- **Views**, each in a file of its own: which services are seen, in which groups and how they are drawn (§6.8). `GET /v1/views`, and
  `?view=` in `/v1/status`, `/v1/stats` and `/v1/topology`; in the MCP, `views_list` and `view`. Saving the diagram of a view
  writes only the `layout` of its file.
- The fragments of the stacks are written with `sources`. **The sets of presets of `elk`, `tig` and `opensearch` are called
  `elasticsearch`, `influxdb` and `opensearch`** (they were `samples` and `ppl`): a scenario that changed one of them in
  `observability.presets` has to name it so. The UI of `sentry` and `glitchtip` are the sources `sentry-ui` and `glitchtip-ui`. A copy of
  the stacks needs `mappings/` too.
- **MCP**: an agent does by it what the API does. `POST /mcp` of `serve` has the state, the topology, the platform's logs and use,
  the hosts, start, stop and restart, and the diagram's layouts; `POST /mcp` of `ops serve`, the logs, metrics and traces. Each has
  tools, resources, prompts and a guide, with the credentials and permissions of the API (docs/OVERSIGHT.md §11.5).
- `--mcp off|read|write` (`OVERSIGHT_MCP`, by default `write`): without `/mcp`, only with what reads, or with all that the
  credential may do. **A credential with `control` may stop services by MCP too**: give an agent one of its own.
- The audit says by which way each action came (`over http`, `over mcp`), and what a request brings can't break its line.

### 0.6.1 (2026-12-25)

- λORM 0.3.2 (it was 0.3.1) in `oversight-ops`. Nothing changes in the configuration or the API.

### 0.6.0 (2026-12-25)

- **`elasticsearch` and `influxdb`** (InfluxDB 3): metrics, logs and traces, so the stacks `elk` and `tig` have theirs. They read
  what an OpenTelemetry Collector writes in Elasticsearch, and what Telegraf's `opentelemetry` input writes in InfluxDB.
- In those two a preset is a λORM query over the samples and what is done with their rows: `rate`, `scale`, `by`, `complement`,
  `quantile` (docs/OVERSIGHT.md §7.1).
- The fragments `elk` and `tig` are written again. Their credentials are now `elasticsearchUser` and `elasticsearchPassword`, or
  `elasticsearchApiKey`, and `influxdbToken`; they were `ELASTIC_API_KEY` and `INFLUXDB_TOKEN`.

### 0.5.1 (2026-12-25)

- λORM 0.3.1 (it was 0.1.25) in `oversight-ops`. Nothing changes in the configuration or the API.
- `docker`: `/v1/stats` and `/v1/services/{id}/stats` answer at once instead of in over a second: the CPU is measured against
  the sample read before, and reading the services takes one. A container not read in the last minute comes without
  `cpuPercent`; it has it a second later.
- The arm64 image is cross-compiled instead of emulated.

### 0.5.0 (2026-12-24)

- **The telemetry is read by λORM** (crate `oversight-telemetry-lambdaorm`): one domain and one query for every backend, in
  place of PromQL, LogQL and TraceQL by hand. New: `victorialogs` and `victoriatraces`, so the stack `victoria` has its
  logs and traces.
- **Breaking: the presets of metrics are λORM queries** over `observability.entities` (docs/OVERSIGHT.md §7.1). A scenario with
  its own presets in PromQL has to write them again: its source is left out, with a warning that names the preset. The
  stacks' sets are now `otel` and `otel-host`.
- **Breaking: `oversight-ops` is a binary of its own**, next to `oversight` in the image and the release: λORM is only there, not
  in the daemon. `oversight ops serve` runs it.
- `{{name}}`, `{{site}}`, `{{attributes.x}}`… in a node's `observability.service` and `attributes` are resolved: they reached
  the backend as written, and nothing was found.
- Logs with a text that has a line break, and the traces of a service with `service.namespace`, answered an error.
- An unknown trace is a `404`.

### 0.4.0 (2026-12-23)

- `serve`: `GET /v1/topology` (layers, nodes and relations) and `GET|PUT|DELETE /v1/layouts/{view}` (permissions `read` /
  `layout`), kept in one YAML document (`--layout FILE`, `OVERSIGHT_LAYOUT`; by default `layout.yaml` in `--state DIR`).
- `ops serve`: traces of a service and a whole trace (adapter `tempo`), one preset of several services to compare them
  (`/v1/metrics/{preset}`) and the hosts' metrics (`/v1/hosts/{id}/metrics[/{preset}]`, `hostPresets`).
- Stacks `lgtm` and `victoria`: presets for containers and hosts.
- Licence: from MIT to Elastic License 2.0.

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
