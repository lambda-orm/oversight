# oversight — environment-agnostic supervision, driven by configuration

oversight is a supervisor of services that knows nothing about the environment it supervises. Everything it does comes from
its configuration: which services exist, where they run, how they relate, in which layers and sites they are drawn, where
their telemetry is read from and who may do what. It is a pnpm + Cargo monorepo with four packages:

- `packages/oversight`: the Rust workspace — the daemon and its CLI (binary `oversight`), the configuration, the use cases,
  the platform adapters, the stack fragments and the examples (`shop`, `plant`);
- `packages/ui`: `@lambdaorm/oversight-ui`, web components to embed in any portal;
- `packages/ide`: `@lambdaorm/oversight-ide`, a web portal (image `flaviorita/oversight-ide`) built from those components, with
  a small backend that proxies to oversight daemons;
- `packages/ide-desktop`: the same IDE as an Electron app for Linux, Windows and macOS.

Licence: **Elastic License 2.0** (ELv2), as λORM and the λORM Data Gateway.

**Status: design; stage A0 built, A1/A2/A7/A8 started (see §14.1).**

The product has three pieces:
- `oversight`: the daemon and its CLI;
- `oversight-ops`: the telemetry reader;
- `oversight-ui`: web components to embed in any portal.

---

# Part A — oversight

## 1. What it is

A supervisor of services that, starting from a **scenario** described in YAML:

1. **Supervises and controls** the services on their **platform**: `docker` (Engine + compose) and `kubernetes`, with
   interchangeable adapters. State of workloads and instances, start/stop/restart, horizontal scaling; port-forward and
   console from the CLI.
2. **Describes** each service: description, ports, endpoints, links (documentation, source code, site, its UI) and free
   attributes.
3. **Draws the topology**: nodes (services and what is not a service), relations, **layers** (lanes), **sites** and
   where each group of services runs, with live state and the allowed actions.
4. **Reads telemetry** (metrics, logs, traces, errors) from the Victoria, LGTM, ELK/OpenSearch, TIG and Sentry/GlitchTip
   stacks, and builds the links to their tools.
5. **Federates**: the oversight of one site shows the state of the nodes of another site. It asks that site's oversight,
   and only for what that one exposes to it.
6. Is **consumed** through the CLI, through an HTTP API (published contract) and through `oversight-ui` in any portal.

**What it is not:** it is not an orchestrator (it does not replace compose or Kubernetes), it does not collect or store
telemetry (it reads it) and it does not authenticate people (it verifies the credentials it receives, §11).

## 2. Principles

1. **Environment-agnostic.** No service name, path, group, role or product concept is in the code. What belongs to a product
   goes in its configuration or in a registered **extension** (§9.4).
2. **Services do not know about oversight; oversight knows about them.** A service does not call it, does not register, and
   carries no SDK, endpoint, label or variable for it. It works the same with or without oversight. What oversight knows
   about each service comes from three places that exist without it:
   - the **platform**: containers, pods, ports, networks, healthcheck, replicas;
   - the **standard telemetry** the service already emits with **OpenTelemetry** (§7.2);
   - its **configuration**, which holds everything else: description, relations, layers, links and the name of each service
     in the telemetry.

   If a service changes, oversight's configuration is adjusted, never the service.
3. **The platform is the source of truth for what it knows**: ports, published ports, networks, healthcheck, actual replicas.
   The configuration adds what the platform does not know: description, relations, layers, sites, links, scale
   limits, port annotations, telemetry conventions, permissions.
4. **The configuration can be generated.** oversight does not require it to be written by hand. A product can generate it
   from its own sources, and the format separates what can be generated (catalog) from what belongs to the instance.
5. **Scenario = fragments.** Platform + telemetry stack + catalog + instance, joined by `include`. No scenario copies
   another.
6. **The daemon does not read telemetry or act as a proxy.** The privileged process keeps the services running. Queries to the
   backends are made by `oversight-ops`, without privileges. Port-forward and console are run by the CLI with the person's
   permissions.
7. **Structured filters, not strings.** A service is identified in the telemetry by attributes, and each adapter builds the
   filter in its own language (§7).
8. **Telemetry cannot bring supervision down.** A configuration error in that part is a warning.
9. **In Kubernetes the cluster rules** (§10.3).
10. **Hexagonal and SOLID**: small ports, adapters by registry, declared capabilities. Adding an adapter or an extension is one
   module + one line (§9).
11. **Lightweight** (§13).

## 3. Components

| Component | Runs as | Does | Does not |
|---|---|---|---|
| `oversight serve` (daemon) | a system service; with the privileges its platform asks for (Docker socket, kubeconfig) | Loads the scenario. Reads the platforms and reconciles what it supervises. Control, desired state, topology with live state, links (a pure function), platform logs and stats, port-forward and console targets. Federation. Runs the extensions. API over a unix socket and, optionally, HTTP. | Query telemetry backends, open ports for people, act as a TTY. |
| `oversight-ops` | an unprivileged user | Metrics, logs, traces and errors queries to the scenario's stores. **Reads the scenario on its own** (same configuration crate): it works with the daemon down, which is when it is needed most. | Control, state. |
| `oversight` (CLI) | the person | Talks to both. Runs port-forward (its own relay or `kubectl port-forward`) and console (`docker exec -it` / `kubectl exec -it`) with the person's credentials. Without `oversight-ops` installed, it links its library and queries directly. | — |
| `oversight-ui` | in the browser, inside a portal | **The whole UI of oversight** (§12) over the HTTP API: topology, layouts and views, services, detail, actions, logs, metrics, traces, errors. | Depend on the portal: the portal only includes it and passes it the URL, credential, language and theme. |

A product can ship the same binary under another name with its own extensions.

## 4. The scenario

### 4.1 Shape

There are two forms, and a file of one can include files of the other. The one to write is `domain`, `application` and `infrastructure` (§4.9); this
is the other, by sections, that oversight works with inside:

```yaml
version: 1
include: [platforms/docker-compose.yaml, stacks/victoria.yaml, catalog.generated.yaml]   # fragments (§4.2)
vars: {…}            # values (§4.3)
instance: {…}        # this instance: name, site, API, cycle, desired state, access (§4.4)
platforms: {…}       # where the services run (§4.5)
observability: {…}   # where telemetry is read from (§7)
auth: {…}            # who may do what through the API (§11)
peers: {…}           # oversight instances of other sites (§6.5)
extensions: {…}      # enabled extensions and their configuration (§9.4)
# catalog (normally generated):
defaults: {…}        # what every service inherits (§4.6)
services: {…}        # the services of every site (§5.1)
nodes: {…}           # what is not a service: hardware, devices, external systems (§6.1)
layers: {…}          # the layers (lanes) of the graph (§6.3)
sites: {…}           # the sites (§6.4)
placement: {…}       # which groups run on which site (§6.4)
order: {…}           # start and stop order (§5.3)
```

### 4.2 Fragments and inclusion

- `include`: paths relative to the file. If they do not exist there, they are looked up in the fragment directories
  (`instance.fragmentPath`; by default the fragment directory shipped with the distribution). Nested includes are allowed,
  without cycles.
- **Merge:** applied in order, and the including file goes on top. Maps are merged key by key; lists and scalars are
  replaced.
- Validation runs on the result. `GET /v1/config` shows it with the origin (file:line) of each key.

The distribution ships **platform fragments** (`platforms/docker-compose.yaml`, `platforms/kubernetes.yaml`) and **stack
fragments** (`stacks/victoria.yaml`, `lgtm.yaml`, `elk.yaml`, `opensearch.yaml`, `tig.yaml`, `sentry.yaml`, `glitchtip.yaml`):
the observability, `fields`, presets and UI of each one, parameterized by `vars`. A scenario is a combination platform × stack ×
catalog of a few lines. The tests load every combination against example catalogs.

### 4.3 Interpolation: two syntaxes

- **`${NAME}` / `${NAME:default}`** is resolved at load time: a key of `vars` or, if not there, an environment variable.
  Defaults can nest. A variable with no value and no default is an error, except `${X:}` (explicitly empty). Secrets always
  come from the environment.
- **`{{name}}`** is resolved per node, when used: `{{name}}`, `{{id}}`, `{{site}}`, `{{workload}}`, `{{service}}` (its name in
  the telemetry), its `attributes`, and in presets `{{matchers}}`, `{{filter}}` and `{{window}}`.
- Single braces = literal text: PromQL, LogQL, TraceQL and LogsQL are not mistaken for a template.

### 4.4 `instance`

| Key | What it is |
|---|---|
| `name`, `description` | Name of this instance. |
| `site` | The site it supervises (§6.4). |
| `api.socket`, `api.socketGroup` | Unix socket: always on, with every permission (local operator). |
| `api.http` | `listen` (off by default) for the HTTP API used by `oversight-ui`, portals and peers; always behind `auth` (§11). |
| `pollInterval`, `statusCacheTtl` | 15 s and 2 s (§13). |
| `stateDir` | Desired state, layouts, views and whatever the instance persists. |
| `initial` | Desired state at first start (`state`, `stopped`). |
| `access.portForward`, `access.console` | Enabled, limits, shells. |
| `fragmentPath` | Where to look for fragments. |

### 4.5 `platforms`

What is written is `infrastructure.out.sources` (§4.9): inside, the ones of the stage are this map.

A map name → platform. `adapter` picks the implementation, and the rest of the keys belong to that adapter, which validates
them. `default: true` marks the one a service takes when it does not name one.

| `docker` | `host` | `kubernetes` |
|---|---|---|
| `endpoint`, `ssh`, `compose.project` (label `com.docker.compose.project`), `compose.dir`/`envFile`/`source`/`noCache` (for `up`/`build`), `events`. | `ssh`, `sudo`, `scope` (`system`, `user`). | `kubeconfig`, `context`, `namespace`, `selector` (with `{{workload}}`), `kubectl` (streams), `watch`, `managedBy`, `allowStop` (§10.3). |

### 4.6 `defaults`

What every service inherits, key by key: `platform`, `workload: "{{name}}"`, `scale`, `links` (with templates),
`observability`, `layer`.

### 4.7 Validation: fatal or warning

- **Fatal** (it does not start; on a reload the previous configuration stays): `instance`, `platforms`, `auth`, supervised
  services with a platform that does not exist, duplicate ids, `order` or relations pointing to unknown nodes, `${…}` with no
  value, unknown keys in those sections.
- **Warning** (what is affected stays disabled): badly configured `observability`, `links`, `peers`, `extensions`; unknown
  `{{…}}` in a stack fragment.
- They are reported in `GET /v1/config` (`warnings`) and in `oversight config check`.

### 4.8 Reload and versions

- **Reload** (`POST /v1/config/reload` or `SIGHUP`): applies everything except `instance.api` and `instance.stateDir`, which
  need a restart (this is reported). If the new configuration has a fatal error, the previous one stays.
- **`version`**: the format of the scenario. An incompatible change raises the version, and oversight reads the previous one
  for at least one version, with a warning.
- **API**: `/v1` only adds fields and routes. An incompatible change is `/v2`, and both live together during the transition.
  Clients ignore unknown fields.

### 4.9 The definition: `domain`, `application` and `infrastructure`

The whole definition is YAML, organised as λORM's schema: the **domain** has every service and how they relate; the
**application**, nothing yet; and the **infrastructure** has two sides:

- **`in`**, who looks: the **views**, each with its layers and its **roles**, that say what is seen of each service (§6.8).
- **`out`**, what oversight reaches: the **sources** where the services run, each with the ones it has; the **stages** (the environments),
  each with some of the sources; where their telemetry is, the networks and the volumes.

The services, their relations and the views are the same in every stage.

```yaml
version: 1
include: [catalog.yaml]              # what several files share; also fragments (§4.2)
instance: { name: shop, site: main }
domain:
  volumes:                         # where the services keep their data
    - { name: orders-data, title: Orders }
  services:
    - name: orders
      group: back
      relations: [{ to: database, kind: writes, required: true }]
    - { name: database, group: back, criticality: N1, volumes: [{ name: orders-data, path: /var/lib/postgresql/data }] }
  # and, if they are needed, nodes, sites, order, defaults
application: {}                    # nothing goes in it yet
infrastructure:
  in:                              # who looks
    views:                           # each one in its file (§6.8)
      - { name: default, file: views/default.yaml }
      - { name: sales, file: views/sales.yaml }
  out:                             # what oversight reaches
    mappings:                        # what a source calls its services, and a store the metrics (§7.1)
      - { name: cluster, services: { orders: shop-orders-api } }
      - { name: mine, entities: {…}, presets: {…}, hostPresets: {…} }
    sources:                         # where the services run
      - { name: local, adapter: docker, compose: { project: shop } }     # without a mapping: the ones it is found with
      - { name: node1, file: sources/node1.yaml }                         # in a file of its own, that the IDE edits
      - { name: cluster, adapter: kubernetes, namespace: shop, mapping: cluster }
    stages:                          # the environments
      - { name: default, title: Development, sources: [local] }
      - { name: production, title: Production, sources: [cluster, node1], vars: { region: eu } }
    observability:                   # where the telemetry is, by signal
      logs: { adapter: loki, url: "${LOKI_URL}" }
      metrics: { adapter: prometheus, url: "${PROMETHEUS_URL}", mapping: mine }
      traces: { adapter: tempo, url: "${TEMPO_URL}" }
      ui: { adapter: grafana, url: "${GRAFANA_URL}" }
    networks:                        # which services belong to each one
      - { name: back, network: shop_back, services: [{ group: back }] }
    volumeMappings:                  # what each volume is on the platform
      orders-data: shop_orders       # or { type: pvc, source: orders-claim }
```

```yaml
# sources/node1.yaml: a machine whose services are systemd units, reached by SSH
adapter: host                      # docker | kubernetes | host
ssh: { host: "${NODE1}", user: deploy, key: /etc/oversight/ssh/id_ed25519, fingerprint: "SHA256:…" }
sudo: true
mapping: { services: { database: postgresql } }
```

- `application` may be left out or empty: anything in it is an error. So is a section in the side that isn't its own.
- **Up to 0.10** the sections were straight in `infrastructure`, without `in` and `out`: it is still read, also in some files and not in others,
  and a file written so stays so when something of it is changed (§4.10). The same section in both ways in one file is an error.
- What has a name is written as a list (`- name: …`) or as a map by name. Lists are joined **by name** when files are merged, not
  replaced. `title` is what people read.
- **A source** is where services run: `adapter`, its settings (§4.5) and its `mapping`. oversight deploys nothing: it connects by the
  adapter to read their state and to act on them (§8).
- **The `mapping` of a source** says which services of the domain it has, and what it calls each one: the name of one of `mappings`, or
  `{ services: { service: name there } }` in place; `{ services: [a, b] }`, if they are called the same. A source without one has, by their
  own names, the services that no other source of the stage says it has.
- **A service may be in several sources of a stage**: it is one, with its instances in several places. It is `running` if it is in all of
  them, and what is asked of it (start, stop, restart) is asked in each one.
- **A stage** has a name, its `sources`, by name, and its `vars`, over the ones of the scenario. Without `sources`, it has all of them. The
  one called `default`, or the first, is what is shown when none is asked for; without `stages`, there is one, with everything.
- **A service that no source of the stage has isn't a failure**: it isn't in that stage (`inStage: false`), isn't counted, and
  isn't waited for by the ones that depend on it.
- **One oversight serves every stage at once**, each one apart: its state, what was stopped on purpose (`stateDir/<stage>`; the default one,
  in `stateDir`) and its permissions (§11.2). A source that doesn't answer leaves `unknown` what is only in it, and a stage that can't be
  loaded says why and doesn't keep the others from being served (§11.1).
- **With `file`**, a source is in a file of its own, relative to the one that names it:
  - it can then be saved from the IDE (§12.1) or by the API, with permission `admin` in every stage, as a source is of all of them. Saving
    writes the file and supervises with it at once, without a restart; if a stage that worked can't be loaded so, the file stays as it
    was. oversight has to be able to write it;
  - if the file isn't there yet, oversight starts with a warning, and the source has no services until it is saved;
  - it is kept as written, with its variables: `${NAME}` and `${NAME:default}` are of the scenario's `vars`, then of the environment of
    oversight (§4.3). Credentials belong there, not in the file.
- **What each one needs.** `docker`: how to reach the engine (`endpoint`, a socket or `tcp://host:port`) and the compose project.
  `host`: nothing more; its services are the units of systemd its mapping names, and the user needs the right to act on them (`sudo: true`
  uses `sudo -n`; `scope: user`, the units of the user). In the image of oversight there is no systemd: a machine is reached with `ssh`.
  `kubernetes`: a kubeconfig (`kubeconfig`, by default `~/.kube/config`), with a token or a certificate (not a program that logs in),
  and `context` and `namespace` if they aren't the kubeconfig's. **Of kubernetes, this version only tries the connection**: the state of
  its services is `unknown`.
- **`ssh`**, in `docker` and `host`, is how another machine is reached: `host`, `port` (22), `user`, and `key` (the path of the private key,
  with its `passphrase`) or `password`. The two secrets are only taken from a variable. In `docker`, `endpoint` is then a socket of that
  machine. **The machine has to be known**: its key is in `knownHosts` (by default `~/.ssh/known_hosts`) or is the `fingerprint`; if it
  isn't, the test tells the one it shows, to be compared with the machine's own.
- **`observability`** has one store by signal: `logs`, `metrics`, `traces`, `errors` and `ui`, each with its `adapter`, its connection
  and the `mapping` of its metrics. With several environments it is a list of sets with a `name`, and each stage names its own
  (`observability: victoria`); without naming one, the set `default`, or the first.
- The services of observability are services as any other: with a `group`, a view includes them (`services: [{ group: observability }]`).
- **Volumes** are of the domain: `domain.volumes` (`name`, `title`, `description`), and in each service `volumes`, by name or
  `{ name, path, readOnly }`. What each one is on the platform is infrastructure: **`volumeMappings`** gives each one its source, or
  `{ type, source }` (`volume`, `bind`, `pvc`…, as the platform calls it).
- **Networks** are infrastructure: `network` is what the platform calls it (without it, its name) and `services`, which ones belong to
  it, chosen as in a view (§6.8); without them, all.
- Volumes and networks **describe**: oversight creates none. The networks a container is in now are the ones of its instances.
- **`placement`** says which groups run on which site, with several (§6.4).
- **`platforms`**, that 0.7.0 had apart, are `sources` now, and the stores of telemetry that were in `sources` are `observability`: a file
  of 0.7.0 is an error that says what to write.
- A store, a mapping or a view that is wrong is left out with a warning (§4.7).
- **What there is** is told by `GET /v1/definition` (`read`): the stage, its sources, the observability, the networks and the volumes. No
  credential is in it; where a store is, only with `telemetry`.
- `config check --show` prints the scenario by sections (§4.1). [`examples/definition`](../packages/oversight/examples/definition)
  is a whole one, and [`lab/oversight`](../lab/oversight) has a file for each of its five labs.

### 4.10 Changing it

Everything the YAML has may also be added, changed and taken out **one thing at a time**, from the IDE (§12.1), by the API (§11.1) or by the
MCP (§11.5). It needs `admin` in every stage, as the definition is of all of them, and that oversight may write its files.

- **A thing** is in a section, by its name: `services`, `volumes`, `nodes`, `layers`, `sites`, `sources`, `stages`, `observability`,
  `mappings`, `networks`, `volumeMappings` or `views`. A signal is `logs` or, of a set, `victoria/logs`. `order`, `defaults`, `placement` and `vars`
  are one thing each, called as their section. `instance`, `include` and `version` are only changed by hand.
- **The files stay as they are written**: only what changes is written again, and the comments and the order of the rest are kept. If a file has
  something that can't be kept so, it isn't touched and the answer says to edit it by hand.
- **Where it goes:** what is there, in its file. What is new, in the first file that can be written; a source and a view, in one of their own,
  `sources/NAME.yaml` and `views/NAME.yaml`. When several files say something of the same thing, each one is changed apart.
- **It is supervised with at once.** If the definition can't be loaded with the change, every file goes back to what it was, and the answer says why.
  What it only warns of (a relation to nobody, a view that shows nothing) is saved, and told in `warnings`.
- **`revision`** is the file as it was read: sent back when saving, a change that somebody made in between isn't lost (`409`).
- The fragments that come with oversight aren't changed: what the scenario says of the same thing wins over them.
- The arrangement of a view (`layout`) is changed in its diagram, and isn't told here.
- `ops serve` reads the definition again when it changes, looking at it at most every 2 seconds, when it is asked something.

## 5. Services

### 5.1 Fields

Key = the service's **id**. The id is unique in the catalog; if the same service exists on two sites, they are two entries
(§6.2).

| Field | What it is |
|---|---|
| `name`, `description` | Name for people and a one-line description. Per-language texts are accepted: `{ en: …, es: … }`. |
| `group` | Unit that moves together between sites (used by `placement`, §6.4, and by the views, §6.8). |
| `layer` | Its layer in the graph (§6.3); by default, its group's. |
| `icon` | The node's icon. |
| `criticality` | How much it matters, in the words of who writes it (`N1`, `high`…). It is shown next to the service and searched by; oversight does not interpret it. |
| `tags`, `attributes` | Free metadata to filter and show: oversight does not interpret them. |
| `repositoryUrl`, `siteUrl`, `wikiUrl` | Its code, its web site and its wiki, if it has them: http(s) URLs. (`site` is where it runs.) |
| `license` | `name` and `url` of its licence: `{ name: MIT, url: https://… }`. |
| `protocols` | What it speaks: `[http, sse, websocket]`. Without it, the ones of its `ports`. |
| `protected` | The API refuses to stop it (`403`); restarting is allowed; the local operator (socket) can stop it. |
| `optional` | It may be missing from the platform without that being an error. |
| `platform`, `workload` | Platform and name on it. |
| `scale` | `min` / `max` (`max: 1` = not scalable). Current and desired replicas come from the platform. |
| `ports` | Annotations by number: `{ 8080: { name: http, protocol: http } }`. Which ports exist and which are published is said by the platform; for a service on the host network, this is the only place. |
| `endpoints[]` | Where it answers: `name`, `url`, `audience` (free text: `people`, `service`, `admin`…), `protocol` (`http`, `sse`, `websocket`, `mcp`; else by the URL) and `docs` (its OpenAPI, a URL or a path). The IDE opens each one in a tab (§12.1); the URL is as the backend of the IDE reaches it. |
| `health` | Only if the platform has no healthcheck: `path` + port. |
| `requires` | External conditions to run (for example a device: `devices: [/dev/…]`); without them the state is `blocked`. |
| `links` | `docs`, `source`, `api`, `site`, `open` (its UI) and other named ones. |
| `volumes[]` | The volumes of the domain it uses (§4.9): `name`, `path`, `readOnly`. |
| `relations[]` | `to` (node id), `label` (what travels), `kind` (`calls`, `reads`, `writes`, `publishes`), `required`. |
| `observability` | `service` (name in the telemetry; by default `{{name}}`), `attributes`, source per signal (name or `false`), `ui`, `queries` (escape hatch). |
| `expose` | Which peers its state is exposed to (§6.5). |

### 5.2 What it returns

```jsonc
{
  "id": "cloud/orders", "name": "orders", "description": "…",
  "site": "cloud", "layer": "backend", "group": "backend", "criticality": "N2", "tags": [], "attributes": {},
  "repositoryUrl": "…", "siteUrl": "…", "wikiUrl": "…", "license": { "name": "MIT", "url": "…" }, "protocols": ["http"],
  "protected": false, "supervised": true,
  "platform": { "name": "compose", "adapter": "docker" },
  "workload": { "kind": "compose-service", "name": "orders",
                "replicas": { "current": 1, "ready": 1, "min": 1, "max": 3 }, "state": "running", "health": "healthy" },
  "instances": [ { "id": "3f2a…", "name": "cloud-orders", "state": "running", "health": "healthy", "restarts": 0,
                   "networks": [ { "name": "apps", "zone": "apps", "address": "172.30.98.12" } ] } ],
  "ports": [ { "port": 8080, "name": "http", "protocol": "http", "published": null } ],
  "endpoints": [ { "name": "public", "url": "…", "audience": "people" } ],
  "links": { "docs": "…", "source": "…", "metrics": "…", "logs": "…", "traces": "…" },
  "dependencies": [ { "id": "cloud/database", "state": "running", "required": true } ],
  "capabilities": ["restart", "logs", "metrics", "traces"],
  "unavailable": { "stop": "protected", "scale": "fixed container name", "errors": "no errors source" }
}
```

`capabilities` = what **the caller** can do with **this** node: platform × scenario × permissions (§11). `unavailable` says
why the rest cannot be done.

### 5.3 Order

`order.start`: a list of groups or ids; whatever is not named goes last. `order.stop`: the reverse, unless declared. The
`required` relations refine the order within a group.

### 5.4 Known services

What people commonly run (PostgreSQL, Kafka, Keycloak, Grafana…) comes described: name, category, description in English and Spanish,
licence, site, repository, tags, protocols, ports, health path, where it keeps its data and, for some, its logo. A service of the
scenario starts from one of them:

```
GET /v1/known-services?q=postgres&category=databases&offset=0&limit=20
GET /v1/known-services/postgres?as=orders-db      # { service, definition }: `definition` is what goes in domain.services
```

- It is a copy, not a reference: what is written in the scenario is all there is, and a new version of oversight doesn't change it.
- Ports and paths are the ones of the official image by default. How it runs here is said by the platform.
- `data` is told and isn't in `definition`: a volume is declared apart (§4.9), with a name of its own.
- Each `http` port gives an endpoint by the name of the service, as another container of its network reaches it.
- They are in the crate `oversight-known`: a YAML per category in `catalog/`, and `catalog/icons/<name>.svg`. Its tests load a
  scenario made of all of them.

## 6. Topology

### 6.1 Nodes

Node = a service of the catalog, or an entry of `nodes`: something that is not a service but is drawn (hardware, devices,
host, external systems). Fields of `nodes`:
- `kind` (`hardware`, `device`, `host`, `external`), `name`, `icon`, `layer`, `site`, `description`, `links`, `relations`;
- `derivesFrom`: its state comes from another node's (for example, a device is `blocked` in the service that uses it). If it
  has none, its state stays `unknown`.

### 6.2 Ids

The canonical id is **`<site>/<name>`**. With a single site, the bare name is accepted and qualified at load time.
Relations, order, layouts, views, the API and the UI always use the canonical one. That way the same service on two sites
does not collide.

### 6.3 Layers

A **layer** is a horizontal band of the graph (*swimlane*): how the architecture is read, distinct from the group (which is
what moves between sites).

```yaml
layers:
  devices:  { name: Devices, order: 0 }
  edge:     { name: Edge, order: 1, groups: [edge, cameras] }
  backend:  { name: Backend, order: 6, groups: [backend] }
```

A node falls in its group's layer, or in the one its `layer` says. These are the layers of a scenario without views, or of the views
that don't say theirs: what is written now is the `layers` of each view (§6.8). A scenario that declares none has one for each group.

### 6.4 Sites and placement

- A **site** is a place where services run, with its own oversight (for example `home`, `cloud`, `edge-3`).
- **`placement`** says which groups (or services) run on which site; in the definition, `infrastructure.out.placement` (§4.9).

```yaml
sites:
  home:  { name: Home }
  cloud: { name: Cloud }
placement: { groups: { edge: home, orchestrator: home, backend: cloud }, services: { auth: home } }
```

- **What an instance supervises** = the services placed on its `instance.site` (§4.4). The rest of the catalog are nodes that are
  drawn and whose state comes from a peer.
- **Where a service runs:** its own `site`, else what `placement.services` says of it, else its group's in `placement.groups`, else the instance's site.
- **Both are optional.** A simple environment (one compose on one machine) writes none of this.

### 6.5 Federation: state of other sites

```yaml
peers:
  cloud: { url: https://oversight.cloud.example/, token: "${PEER_CLOUD_TOKEN}", site: cloud, timeout: 3s }
```

- The daemon asks each peer for `GET /v1/topology/status` and paints the nodes of that site. With no answer, they stay
  `unknown` and are marked `remote`.
- **Each oversight decides what it exposes to each peer.** By default, nothing. `expose` per service, or a rule in `auth`
  for the peer's credential: a filter by attributes (for example, only the nodes whose `attributes.tenant` equals the peer's).
  A shared site never shows one tenant's nodes to another.
- **Actions on remote nodes are not offered**, unless the peer explicitly allows them to that credential (`auth`). Each site
  acts on its own.

### 6.6 Hosts and platform nodes

Besides the services, oversight shows **where they run**: the **hosts** (in docker, the Engine's machine) or the cluster's
**nodes** (in Kubernetes).
- **From the platform** (`HostReader`): name, operating system, kernel, architecture, total CPU and memory, runtime version,
  state (in Kubernetes: `Ready`, memory, disk and PID pressure, `cordoned`), labels, and which instances run on each one.
- **From the telemetry** (`oversight-ops`): CPU usage, load, memory, disk, network, temperature and GPU. They come from the
  standard OpenTelemetry host metrics (`system.*`, from the collector's `hostmetrics` receiver) or, if the environment uses
  another source (node-exporter, Telegraf), from the presets of the stack fragment.
- **In the topology**, each host is a `kind: host` node, in its layer, with its instances. The view per host groups the
  services by the machine they run on.
- Actions on a host (cordon/drain in Kubernetes) only with the `admin` permission and if the adapter offers them. Docker has
  none.
- `oversight-ui` shows them with `<ov-hosts>` / `<ov-host>`: state, live and historical resources, instances.

### 6.7 State

One pass = one read per platform, plus HTTP health only for the services with `health`. Possible states:
- `running`, `starting`, `stopped`, `blocked`;
- `degraded`: fewer ready replicas than desired;
- `missing`: declared and does not exist; not an error if `optional`;
- `unknown`: the platform or the peer did not answer.

A relation is `up` if both its ends are running. A dependency that is down does **not** degrade the service that depends on
it: it goes in `dependencies`. What the platform has and the catalog does not declare is reported as `undeclared` and left
alone.

### 6.8 Views

A view says **which services are seen, in which layers and how they are drawn**. Each one is a file that the scenario names in
`infrastructure.in.views`:

```yaml
# views/sales.yaml
name: sales
title: { en: Sales, es: Ventas }
description: From the shop to the orders
services: [web, "order*", { tag: sales }, { group: telemetry, exclude: true }]
layers:                            # in their order
  - { name: people, title: What people see, services: [web] }
  - { name: data }                 # without services: the group of that name
  - { name: rest, services: ["*"] }
layout:                            # how it is drawn (§12)
  grid:
    people: { x: 0, "y": 0, w: 4, direction: vertical }
```

- `services` chooses services and nodes: a name (or `site/name`), or a map with `name`, `group`, `layer`, `tag`, `site` or `kind`, which
  all have to match. `*` stands for any text, and `exclude: true` leaves out what it matches, wherever it is in the list. Without
  the key, everything.
- `layers`: each one with its `services`, chosen in the same way. A node is in the first one that has it; the ones in none of them go
  without a layer. **The layers are of the view, not of the domain**: the same services are in some in one view and in others in
  another. Without the key, one for each `group` of the services, by name, or the ones of the scenario if it declares some (§6.3).
  (0.7.0 called this key `groups`: it is still read.)
- `layout` is written by the UI when the diagram is saved: **only that block changes**, the rest of the file stays as it is written,
  its comments too. For that the file has to be writable by the daemon; a view that isn't can be looked at, not arranged.
- The file is read on every request: an edit by hand shows at the next load. A view added to the scenario needs a restart.
- **`default` is what the UI shows at first, and there is always one**: if the scenario doesn't declare it, it is everything by its
  layers, and its layout is in `layout.yaml`. (Before it was called `layers`: that name still answers.)
- A view alone takes nothing away: whoever may `read` reads every service without `view`. What limits is a **role**.

**Roles.** A view may say who looks at it, and which of its services each one sees:

```yaml
# views/sales.yaml
name: sales
services: [web, "order*", database]
roles:
  - { name: seller, title: { en: Sellers, es: Vendedores }, services: [web] }
  - { name: operator, title: Operators }      # without services: all that the view shows
  - name: support
    see: [logs, metrics]                      # of its services; without it, everything
    services:
      - "order*"
      - { name: database, see: [metrics] }    # of this one, only this
```

- `services` chooses as the ones of the view do, and only among what the view shows. An empty list is an error. A role's name has no `.`:
  outside the view it is `view.role`, `sales.seller`.
- **`see`** is what it sees of each service, besides that it is there and how it is: `logs`, `metrics`, `traces`, `alerts` and `resources` (what it
  uses now). In the role, it is of all its services; in one of its `services`, of the ones that item chooses, and **the last item with `see` that
  matches a service wins**. Without it, everything; `see: []`, only its state. With `exclude` it is an error.
- What isn't seen is `403`, and is left out of what is asked of several: the use of all, the alerts, the traces (a span of a service whose traces
  aren't seen isn't told) and the links to the tools. Each service says in `sees` what who asks sees of it: the UI has only those tabs.
- **A role gives no permission**, it only takes away: `logs` still needs the permission `logs`, and `metrics`, `traces` and `alerts`, `telemetry` (§11.2).
- **A credential with `roles`** (§11.2) sees only what they see, in every request: the state, the diagram, the logs, the use, the control, the
  telemetry, the traces (without the spans of the others), the alerts and the MCP. Anything else is answered as if it weren't there (`404`). With
  several roles, of a service it sees what any of them does; each view has what its own let it see, and what isn't of a view, all of them together. Of the views, only theirs are listed.
- What is of the whole isn't for a credential with roles: it never has `admin` nor `layout`, it isn't told of what runs undeclared nor why a platform
  can't be read, and a host only if it is a node of the domain that it sees. What a service writes in its own logs isn't filtered.
- Whoever has no roles can look as one: `?view=sales&role=seller`, or in the UI, next to the view.

## 7. Telemetry

### 7.1 Sources

`observability` has a map per **signal** (`metrics`, `logs`, `traces`, `errors`, `alerts`), plus `ui` and `presets`. Each entry is an
adapter with its connection.

- **Connection:** `url`, `headers` (credentials through `${…}`), `timeout`, limits and the adapter's own keys.
- **`service` + `port`** instead of `url`: a service of the catalog, and the platform gives the path. In Kubernetes it is an
  internal port-forward; in docker it is the container's address, only if the configuration allows it (`allowDirect: true`),
  because it can bypass network segmentation.
- **`fields`**: what each OpenTelemetry attribute (§7.2) is called in that backend. With that, the adapter builds the filter
  in its language:
  - Loki `{service_name="x"}`, VictoriaLogs, Prometheus, Tempo…: written by λORM's dialect of each one (§7.3);
  - Elasticsearch `term service.name`;
  - InfluxDB `"service" = 'x'`;
  - Sentry `project:x`.
- **`scope`**: attributes that are **always** added to that source's filter (for example `tenant: ${TENANT}`). Useful when
  the backend is shared; it does not replace the backend enforcing its own isolation.
- **`entities`**: what the metrics' presets read, a λORM entity by metric (`metric`, with `*` for several) and what its
  labels and values are called (`properties`: a label, `value`, `rate`, `_count:rate`, `_bucket:rate`). Each one has also
  `time` and `labels`.
- **`presets`**: named queries (`up`, `cpu`, `memory`, `httpRate`, `httpErrors`, `httpP95`). In `lgtm` and `victoria` they are
  λORM's, the same for both: `{{matchers}}` in the filter is the service, the range, the step and the window of `rate`; of
  each row, `value` is the series' value, `labels` all of its labels, and any other column a label. **A native query
  (PromQL…) is not accepted**: a wrong preset leaves its source out with a warning that names it. In the stacks without an
  adapter yet they are in the backend's language (`{{filter}}`, `{{window}}`).
- **In a store of rows** (`elasticsearch`, `influxdb`) the engine has no `rate`: a preset groups the samples by
  `dateBin(p.time, '{{step}}')`, and is that query or a block with it and what is done with its rows. `query` (one, or a list
  whose series go together), `rate` (`counter`: the values only grow; `delta`: each one is what was added), `scale`, `by`
  (the labels that stay; the others are added up), `complement` (1 − value), and `quantile` with `bounds`: the query counts
  the rows up to `bound`, and is asked for once by each. A numeric column is declared `number:<column>`. The step is never
  under `minStep` (default 30 s).
- **In `infrastructure.out`** (§4.9) `entities` and `presets` are of a **mapping**, that the
  store of the metrics names.
- **`ui`**: the tool people look at it with, that the links of each service go to (§7.7).

### 7.2 What it assumes about the services: OpenTelemetry, nothing else

oversight does not define a contract of its own. It assumes the services emit metrics, logs and traces with
**OpenTelemetry**, following its semantic conventions, to whatever collector the environment has. oversight reads the result
in the backends.

- **Identity:** the `service.name` (and, if present, `service.namespace`, `deployment.environment.name`) that each service
  already declares. oversight learns it from its configuration: the node's `observability.service` (by default, its name)
  and `attributes`. If a service has a different name in the telemetry than in the catalog, the catalog is fixed, not the
  service.
- **Signal names:** those of the conventions (`http.server.request.duration`, in Prometheus
  `http_server_request_duration_seconds_*`; log severity and body). The presets of each stack fragment are written against
  them.
- **How each backend stores them** (`service.name` → `service_name` in Loki, `service` in VictoriaLogs…) belongs to the
  source's configuration (`fields`) and to the environment's collectors.
- A service that does not emit a signal simply does not have it: oversight reports it in `unavailable` and does not fail.
- **Health:** the healthcheck the platform already has is used, or a health endpoint the service already exposes (`health`,
  §5.1). Never one made for oversight.

### 7.3 Adapters

| Signal | Adapters | Stack |
|---|---|---|
| metrics | `victoriametrics`, `prometheus` (Mimir, Thanos) | Victoria, LGTM |
| metrics | `elasticsearch`, `opensearch` | ELK / OpenSearch |
| metrics | `influxdb` (v3 SQL/InfluxQL, v2 Flux) | TIG |
| logs | `victorialogs`, `loki`, `elasticsearch`, `opensearch`, `influxdb` | Victoria, LGTM, ELK, TIG |
| traces | `victoriatraces`, `jaeger`, `tempo`, `elasticsearch`, `opensearch`, `sentry`, `zipkin` | Victoria, LGTM, ELK, Sentry |
| metrics, of hosts | `netdata` (also of containers), `zabbix` | Netdata, Zabbix |
| alerts | `alertmanager` (Alertmanager, Grafana, Mimir), `signoz`, `netdata`, `zabbix` | next to any |
| errors | `sentry` (`flavor: sentry \| glitchtip`) | Sentry / GlitchTip |
| ui | `grafana`, `vmui`, `jaeger-ui`, `kibana`, `opensearch-dashboards`, `openobserve-ui`, `signoz-ui`, `web` (§7.7) | — |
| logs, stats (platform) | from the daemon (`docker logs`, `pods/log`, stats) | all |

Built: `prometheus`, `victoriametrics`, `loki`, `victorialogs`, `tempo`, `victoriatraces`, `elasticsearch`, `opensearch`, `influxdb` (v3; the
three signals each), `openobserve` (logs and traces), `quickwit` and `greptimedb` (logs), **by λORM** (crate
`oversight-telemetry-lambdaorm`): one domain and one query for every backend, whose dialect writes PromQL, LogQL, TraceQL or
LogsQL. Elasticsearch and SQL too. Values are parameters, never text of a query. `victoriatraces` doesn't give the spans of the last 30 seconds (its
`-search.latencyOffset`), and VictoriaMetrics needs `-opentelemetry.usePrometheusNaming` for the names of `entities`. `elasticsearch` reads what the
Collector's `elasticsearch` exporter writes, and `influxdb`, what Telegraf's `opentelemetry` input does; how each one has to be
set is in its fragment, and `lab/stacks/elk` and `lab/stacks/tig` have it working. A search of traces there looks at the
service's latest 3000 spans.

**`jaeger`** (crate `oversight-telemetry-rest`) isn't by λORM: it is an API without a language. It speaks its two forms, the classic one
(`/api/traces`) and v3, the only one Jaeger 2 searches with, and finds out which one there is. By it are read the traces of:

| Store | `url` |
|---|---|
| Jaeger | `http://jaeger:16686` |
| GreptimeDB | `http://greptimedb:4000/v1/jaeger` |
| Quickwit | `http://quickwit:7280/api/v1/<index>/jaeger` |

Four stores speak several APIs, and a stack takes each signal by its own (`fragments/stacks`):

| Store | Metrics | Logs | Traces |
|---|---|---|---|
| OpenObserve | `prometheus` (`/api/<org>/prometheus`) | `openobserve` | `openobserve` |
| GreptimeDB | `prometheus` (`/v1/prometheus`) | `greptimedb` | `jaeger` |
| Quickwit | it has none | `quickwit` | `jaeger` |
| SigNoz | `prometheus` (`/prometheus`) | `signoz` | `signoz` |

`opensearch` reads what the Collector's `opensearch` exporter writes, that has no metrics: they are of another store. In the logs of Quickwit a text is looked
for by whole words. What the rest of the tools need is in [OBSERVABILITY_ADAPTERS.md](OBSERVABILITY_ADAPTERS.md).

**`signoz`** (the same crate) reads logs and traces by its API v5. What is looked for goes in the variables of its query, never in the text of its filter. A search of
traces looks at the service's latest 3000 spans.

**`netdata`** and **`zabbix`** (the same crate) know of hosts. Their metrics are always called the same, so their presets are in the adapter, not in a mapping.

- **`netdata`** has the eight presets of a host and, of a service, the four of its container: `container` says how it is called
  (`shop-{service.name}-*`; by default, as the service). One of a host or a parent with many: `host.name` is the node. The ones of Kubernetes
  aren't read.
- **`zabbix`** has, of a host, `cpu`, `load`, `memory`, `memoryUsed`, `swap`, `filesystem` and `network`, by the keys of the items of its templates for the
  agent (Linux); its templates don't say the bytes of the disks. The host is found by its technical or its visible name. Of a day before, it answers by the hour, by
  the trends. By service it has no metrics.

Families with the same API share code:
- `prometheus` / `victoriametrics`;
- `jaeger`, with GreptimeDB and Quickwit;
- `elasticsearch` / `opensearch`;
- `kibana` / `opensearch-dashboards`;
- `sentry` / GlitchTip.

### 7.4 Traces between services

`GET /v1/traces?services=a,b` of `oversight-ops` has the latest traces any of those services took part in and, in each one and in all
together, **who calls whom**: how many times, how many failed and how long it took, as the one that calls sees it.

- **A service that sends its spans** is known by its `service.name` (§7.2). A call between two needs both to send them, and the one that
  calls to pass the W3C `traceparent`.
- **What sends none** (PostgreSQL, MySQL, a cache, another's API) is known by the span of the one that calls it: `peer.service`,
  `server.address` or, without an address, the topic or the engine (`db.system.name`). If that is what a service of the domain is called, by
  its name, its `workload` or its name in a source, it is that service; otherwise it is told by its address. A name of two services is of neither.
- **Who calls without sending its span** isn't guessed: it is told as a caller without traces.
- With `between=true`, only the traces where a known one calls another. A trace of several services is asked for whole: 200 at most.

### 7.5 Licences

The adapters only speak each backend's HTTP API: they do not link or distribute its code. Choosing which stack is
**deployed** is the environment's decision; the table is for whoever decides.

| Stack | Licences |
|---|---|
| Victoria | VictoriaMetrics/Logs/Traces, vmagent, Fluent Bit: Apache 2.0 |
| LGTM | Loki, Grafana, Tempo, Mimir: AGPL-3.0; Alloy: Apache 2.0 |
| ELK / OpenSearch | Elasticsearch, Kibana: AGPL / SSPL / Elastic License — OpenSearch, Dashboards, Data Prepper: Apache 2.0 |
| TIG | Telegraf: MIT; InfluxDB 3 Core: MIT/Apache 2.0; Grafana: AGPL |
| Sentry / GlitchTip | Sentry self-hosted: Functional Source License — GlitchTip: MIT |

Dependencies of oversight itself: only permissive licences (`ureq`, rustls, Lit, uPlot — §12), except JointJS
(MPL-2.0, copyleft per file), used unmodified, and λORM (ELv2, as oversight).

### 7.6 Alerts

`GET /v1/alerts` of `oversight-ops` has the alerts **that fire now** in every source of `alerts`; with `?services=a,b`, only the ones of those services.
oversight reads them: the rules, the silences and who is told stay in each tool.

- **Of which service** one is, by its labels: `service.name` or `service_name`, the identity of its telemetry (§7.2); if not, `service`, `job`,
  `container`, `app` or `deployment`, when it is a name the service has. One that is of none is told too, without `serviceId`, with its `host` if it says it.
- **`level`** is `critical`, `warning` or `info`, whatever its tool calls it (`severity`). What isn't known is a `warning`.
- The most serious come first, and the silenced ones last.
- A source that can't be read is in `errors`, with the reason: that nothing fires and that it isn't known aren't the same.

| Adapter | `url` | The service of an alert |
|---|---|---|
| `alertmanager` | `http://alertmanager:9093`; Grafana, `http://grafana:3000/api/alertmanager/grafana` | the labels of the rule |
| `netdata` | `http://netdata:19999` | the container of the chart, by `container` |
| `signoz` | `http://signoz:8080` | the labels of the rule |
| `zabbix` | `http://zabbix-web:8080` | the tag `service.name` or `service` of the trigger |

### 7.7 Links to the tools

`GET /v1/services/{id}/links` of `oversight-ops` says where each tool of `ui` shows the metrics, the logs and the traces of a service over the last `since`
seconds, and `GET /v1/traces/{id}/links`, where it shows a trace. Nothing is asked of the tool: the address is written from its block and the one of the store it
reads (its `adapter`, `fields` and table; never its credential), by the crate `oversight-telemetry-links`.

- **`url` is the address the browser opens it by**, that isn't the one of the network of the containers. Each fragment has it in a variable of its own
  (`grafanaUrl`, `vmuiUrl`, `openobserveUiUrl`…). `title` calls the tool in another way.
- Each person enters the tool as they do there: a link has no credential.
- A signal whose store the tool doesn't read has no link.
- In a service, `observability.ui` is the name of the only tool it has links to, or `false`: none.

| Adapter | Its keys | What it opens |
|---|---|---|
| `grafana` | `datasources`: the uid by type (`prometheus`, `loki`, `tempo`, `jaeger`, `influxdb`, `victoriametrics-logs-datasource`); `orgId` | Explore. The metrics of InfluxDB have no link: each one is a table |
| `vmui` | `url`, the page of VictoriaMetrics; `logs`, the one of VictoriaLogs; `traces`, the one of VictoriaTraces | Each page with its query |
| `jaeger-ui` | | Its search, and the trace |
| `kibana`, `opensearch-dashboards` | `dataViews`: the id of the one of `logs`, `metrics` and `traces`; without it, the one by default | Discover |
| `openobserve-ui` | `organization` | Logs and Traces |
| `signoz-ui` | | The page of the service, the two explorers, and the trace |
| `web` | `metrics`, `logs`, `traces`, `trace`: the template of each address | Any other tool |

In a template of `web`, `{{service.name}}` and the other attributes of the service, `{{range}}` (`1h`), `{{seconds}}` and `{{traceId}}` are written as an address needs them:

```yaml
ui: { adapter: web, title: Perses, metrics: "https://perses.example/projects/shop/dashboards/service?var-service={{service.name}}" }
```

`sentry-ui` is read and has no links yet: they come with the errors.

## 8. Platforms

### 8.1 How each one is spoken to

| Operation | docker | kubernetes |
|---|---|---|
| State | Engine API `GET /containers/json` filtered by project (one call per pass) + detail only of what changed | workloads and pods of the namespace by `labelSelector`, or `watch` |
| Networks | `GET /networks`; the zone comes from the label the configuration names (`zoneLabel`) | NetworkPolicies (reported) |
| Events | `GET /events` | `watch` |
| Start / stop | `docker compose up -d` / `stop` | only with `allowStop` (§10.3) |
| Restart | `POST /containers/{id}/restart` | rollout restart |
| Scale | `docker compose up -d --scale` (§10.2) | `scale` subresource (§10.3) |
| Logs / stats | `/containers/{id}/logs`, `/stats` (daemon) | `pods/log`, `metrics.k8s.io` |
| Port-forward | the CLI: relay to the address the daemon resolves | the CLI: `kubectl port-forward` |
| Console | the CLI: `docker exec -it` | the CLI: `kubectl exec -it` |

- **D1: Docker through the Engine API**, with a minimal HTTP/1.1 client over the unix socket. Compose only for `up`, `build`
  and `--scale`.
- **K1: Kubernetes through the REST API** (`ureq` + rustls, sync). Streams are run by `kubectl` from the CLI. Built: trying the
  connection (§4.9); supervising by it comes next.
- **H1: `host` through `systemctl` and `journalctl`**, each service a unit: state, start, stop, restart, logs and what it uses. It has no
  events nor scaling.
- **S1: another machine, by SSH** (`russh`): docker's socket through a channel, and the commands of `host` in it. No tunnel is left open
  in the machine, no `ssh` program is needed, and a machine that isn't known is refused (§4.9).
- **`fake`: an in-memory platform**, configured with scripted states and events. It is used for the tests of the
  application, the contract and the UI, and for the `oversight-ui` example app without Docker. It proves the core does not
  depend on docker.

## 9. Architecture

### 9.1 Crates

- `oversight-domain`: nodes, services, workloads, instances, relations, layers, sites, capabilities, pure rules.
- `oversight-config`: scenario, fragments, merge, interpolation, validation.
- `oversight-application`: ports, use cases, Facade with its guard (§11).
- `oversight-platform-docker`, `oversight-platform-host`, `oversight-platform-kubernetes`; `oversight-ssh`, the way of the first two to
  another machine.
- `oversight-telemetry-lambdaorm`: the telemetry adapters, by λORM (§7.3); only `oversight-ops` has it; and `oversight-telemetry-jaeger`, the API of Jaeger. `oversight-telemetry`
  is the former ones (PromQL, LogQL and TraceQL by hand): only what the tests compare with, in no binary.
- `oversight-known`: the known services (§5.4), embedded.
- `oversight-federation`: peer client.
- Binaries `oversight` (daemon + CLI) and `oversight-ops`.
- A product adds its extensions in a crate of its own and builds its binary (§9.4).

### 9.2 Ports

```rust
// Platform (daemon)
trait WorkloadReader  { fn snapshot(&self, scope: &[ServiceRef]) -> AppResult<PlatformSnapshot>; }
trait WorkloadControl { fn start(..); fn stop(..); fn restart(..); fn up_all(..); fn rebuild(..); }
trait Scaler          { fn scale(&self, s: &ServiceRef, replicas: u32, force: bool) -> AppResult<()>; }
trait TargetResolver  { fn resolve(&self, i: &InstanceRef, port: u16) -> AppResult<AccessTarget>; }
trait PlatformEvents  { fn subscribe(&self, wake: Waker) -> AppResult<()>; }
trait PlatformLogs    { fn logs(&self, i: &InstanceRef, q: &LogQuery) -> AppResult<LogStream>; }
trait PlatformStats   { fn stats(&self, i: &[InstanceRef]) -> AppResult<Vec<InstanceStats>>; }
trait HostReader      { fn hosts(&self) -> AppResult<Vec<Host>>; }       // hosts (docker) or nodes (kubernetes), §6.6

// Federation and persistence (daemon)
trait PeerStatus      { fn status(&self, peer: &PeerRef) -> AppResult<Vec<NodeStatus>>; }
trait StateStore      { fn load(..); fn save(..); }          // desired state, layouts, views (files in stateDir)
trait CredentialCheck { fn check(&self, cred: &Credential) -> AppResult<Principal>; }   // §11

// Telemetry (oversight-ops / CLI)
trait MetricsQuery { .. }  trait LogQuery { .. }  trait TraceQuery { .. }  trait ErrorQuery { .. }
trait UiLinks      { fn service(&self, q: &LinkQuery) -> Option<String>; fn trace(..) -> Option<String>; }     // pure
```

Each adapter publishes its **capabilities**, per node when they depend on it. What is not supported is
`Unsupported { op, reason }` → `501`. The application never does a `match` on the adapter type.

### 9.3 Registry

`PlatformFactory`, `TelemetryFactory`, `CredentialFactory` and `ExtensionFactory` are registered by name. Each one receives
and validates **its own** configuration block.

### 9.4 Extensions

What an environment needs besides supervising, without putting it in the core. Examples: a host firewall, a network agent,
recreating containers when hardware returns, signed releases, housekeeping.

```rust
trait Extension {
    fn name(&self) -> &'static str;
    fn on_tick(&self, ctx: &TickCtx) -> AppResult<()>;                    // after each pass
    fn on_action(&self, a: &Action, ctx: &ActionCtx) -> AppResult<()> { Ok(()) }  // before/after start/stop…
    fn routes(&self) -> Vec<ExtensionRoute> { vec![] }                       // its own API under /v1/ext/<name>/
    fn status(&self) -> Option<serde_json::Value> { None }                  // shown in /v1/config
}
```

An extension is enabled in `extensions.<name>` with its configuration. Its error does not stop supervision: it is reported
and disabled.

## 10. Operations

### 10.1 Control

start/stop/restart on what is supervised, honouring `protected` (the API answers `403`; the local operator through the socket
can). The desired state (services stopped on purpose, replicas) is saved in `stateDir` and reconciliation keeps it, except
in Kubernetes (§10.3).

### 10.2 Scaling in docker

Validated against `scale`, it stays in the desired state. Compose does not scale services with a fixed container name or
IP: for those the adapter reports `scale` as unavailable, with the reason.

### 10.3 Kubernetes: the cluster rules

- No desired state of its own.
- Start/stop only with `allowStop: true`.
- Restart, yes.
- Scaling returns `409` with the reason if there is an HPA or if `managedBy` detects Helm or Argo, unless `force`.

### 10.4 Port-forward and console

1. The CLI asks the daemon for the target (`/v1/nodes/{id}/target`).
2. The CLI listens on loopback and relays, or runs `kubectl`.
3. Console: `docker exec -it` / `kubectl exec -it` in the person's terminal.

No component offers a console or port-forward over HTTP. `oversight-ui` shows the command to copy.

### 10.5 CLI

- `oversight status | nodes | node <id> | instances <id>`.
- `oversight start | stop | restart <id>`, `oversight scale <id> <n>`.
- `oversight port-forward <id> [local:]remote`, `oversight console <id>`.
- `oversight logs | metrics | traces | errors <id>`, `oversight links <id>`.
- `oversight topology`.
- `oversight config check <file>`.
- `oversight serve [--read-only]`: with `--read-only` it reads and serves, but does not control or run extensions. Useful to
  run next to another instance (parity, testing).

## 11. HTTP API and permissions

### 11.1 Contract

OpenAPI published with the binary (`/v1/openapi.json`). It is the same contract for the remote CLI, the portals,
`oversight-ui` and the peers.

| Method and path | What it does | Permission |
|---|---|---|
| `GET /v1/nodes`, `GET /v1/nodes/{id}` | Nodes and detail (§5.2) | `read` |
| `GET /v1/topology` | Nodes, relations, layers, sites, with state and capabilities | `read` |
| `GET /v1/topology/status` | States only, filtered by what is exposed to the caller (peers) | `read` |
| `GET /v1/hosts`, `GET /v1/hosts/{id}` | Hosts or nodes, with their state and their instances (§6.6) | `read` |
| `GET /v1/definition` | The stage, its sources, observability, networks and volumes (§4.9) | `read` |
| `GET /v1/known-services[?q=&category=&offset=&limit=]`, `GET /v1/known-services/{name}[?as=]` | The services people commonly run, by pages, and one with what the scenario writes for it (§5.4) | `read` |
| `GET /v1/stages` | The stages this credential may read, and which one couldn't be loaded | `read` in some of them |
| `/stages/{stage}/…` | Everything here, of that stage: `/stages/production/v1/status`, `/stages/production/mcp`. Without it, of the default one. A stage that couldn't be loaded answers `503` | the ones of that stage (§11.2) |
| `GET /v1/config/sources` | Every source, of any stage | `admin` in every stage |
| `GET\|PUT /v1/config/sources/{name}` | A source as written, its file and whether it can be saved; saving it, and supervising with it at once (§4.9) | `admin` in every stage |
| `GET /v1/config/definition` | What the YAML has, by section, in which files, and which can be written (§4.10) | `admin` in every stage |
| `GET\|PUT\|DELETE /v1/config/definition/{section}/{name}` | A thing as each file says it; writing it (`{ value or yaml, file?, revision? }`) and taking it out (`?file=`), and supervising so at once | `admin` in every stage |
| `POST /v1/config/yaml` | From a value to its YAML or back, without saving | `admin` in every stage |
| `POST /v1/config/sources/{name}/test` | Tries the one of the body, without saving, with the variables of the stage: version, hosts, what it runs, and which services it has or not. An error names the variables, not their values | `admin` in every stage |
| `GET /v1/events` | Live state changes (Server-Sent Events: `node`, `relation`, `peer`, `config`). The UI uses it and reads `/v1/topology` again if it drops. | `read` |
| `GET /health/live`, `GET /health/ready` | Health of oversight itself (`ready`: it loaded the scenario and read each platform at least once) | no credential, state only |
| `POST /v1/nodes/{id}/{start\|stop\|restart}` | Control | `control` |
| `PUT /v1/nodes/{id}/replicas` | Scaling | `scale` |
| `GET /v1/nodes/{id}/logs` | Platform logs | `logs` |
| `GET /v1/nodes/{id}/target` | Port-forward / console target | `access` (socket only by default) |
| `GET /v1/views` | The views of the scenario, `default` the one shown at first (§6.8). `?view=` in `/v1/status`, `/v1/stats` and `/v1/topology`: only what it shows, by its layers; with `&role=`, only what that role sees, also in `/v1/services/{id}` | `read` |
| `GET\|PUT /v1/layouts/{view}` | Graph layout per view, kept in the view's file | `read` / `layout` |
| `PUT\|DELETE /v1/views[/{id}]` | Pending: each person's personal views (groups, visible nodes), by their `sub` | `read` |
| `GET /v1/config`, `POST /v1/config/reload` | Resolved configuration (secrets masked), warnings; reload | `admin` |
| `oversight-ops`: `GET /v1/telemetry/{signal}/{name}/test` | Whether a store answers, and in how long (`logs`, `metrics`, `traces`) | `telemetry` |
| `/v1/ext/<name>/…` | Extension routes | whatever each one declares |
| `oversight-ops`: `GET /v1/traces?services=a,b`, `GET /v1/traces/{id}` | The traces between services, and one whole, with who calls whom (§7.4) | `telemetry` |
| `oversight-ops`: `GET /v1/services/{id}/links[?since=3600]`, `GET /v1/traces/{id}/links` | Where the tools show a service, or a trace (§7.7) | `telemetry` |
| `oversight-ops`: `GET /v1/nodes/{id}/{metrics\|logs\|traces\|errors}` | Telemetry | `telemetry` |

### 11.2 Credentials and permissions

oversight does not authenticate people: it verifies the credential it receives and translates it into **permissions**
(`read`, `control`, `scale`, `logs`, `telemetry`, `access`, `layout`, `admin`), with an optional **scope** over nodes.

```yaml
auth:
  socket: operator                       # the unix socket: every permission (local operator)
  credentials:
    portal:
      adapter: jwt                       # jwt | token | none
      issuer: https://id.example/
      jwks: https://id.example/.well-known/jwks.json
      audience: oversight
      permissions:                       # from claims to permissions
        - { when: { roles: admin }, grant: [read, control, scale, logs, telemetry, layout] }
        - { when: { roles: operator }, grant: [read, logs, telemetry] }
      scope: { attributes: { tenant: "{{claims.tenant}}" } }    # only the nodes of their tenant
    peer-home:
      adapter: token
      token: "${PEER_HOME_TOKEN}"
      grant: [read]
      scope: { attributes: { tenant: home-1 } }
```

- **By stage:** in a credential, `stages: { production: [read] }` is what it may do there, in the place of its `grant`. A rule of
  `permissions` may have `stages` too; if the credential says something of a stage, only the rules that name it count there. The name of a
  stage that isn't defined is a fatal error: it would be a permission nobody meant.
- **Only a part:** `roles: [sales.seller]` in a credential, or in a rule of its `permissions`, limits it to what those roles of the views see
  (§6.8). It adds up over the rules that match, and **one with `roles` is enough to limit**: whoever is to see everything matches none of them. A
  credential whose rules have `roles` and that has a `grant` of its own is warned of: who matches no rule would see everything. A role that no
  view has is a fatal error and, if its view changes while it runs, `403`.
- Each node's `capabilities` is computed with the caller's permissions.
- `access` is never granted over HTTP, unless the configuration says so explicitly.
- A failed verification is `401`; something not allowed, `403`. On a verification error (for example the JWKS cannot be
  reached) access is denied: it fails closed. The JWKS keys are kept in memory and refreshed; a JWKS that is down does not
  invalidate the keys already known while they have not expired.

oversight emits **its own telemetry through OpenTelemetry (OTLP)**, configured with the standard `OTEL_*` variables, like any
service: duration of each pass, reads per platform, errors per peer and per adapter, actions by outcome, spans of each
request and each action. It has no `/metrics` of its own.

### 11.3 Transport

oversight does not terminate TLS or publish itself. The HTTP API listens on loopback (or on an internal network) and is
published **behind the environment's gateway or reverse proxy**, which adds TLS. The same goes for peers between sites. The
unix socket needs none of this.

### 11.4 Audit

Each action (start, stop, restart, scale, reload, layout, and the extension routes that ask for it) is recorded with:
- who: the principal, the credential and its origin;
- what, and on which node;
- outcome and duration.

It goes as one JSON line to standard output (the environment collects it like any log) and, optionally, to a file in
`stateDir` with rotation. Reads are not audited.

### 11.5 MCP

An agent does by the Model Context Protocol what the HTTP API does. It is one more transport of the same use cases: the same
credentials (§11.2), the same permissions, the same audit (§11.4). There are two servers, one per process, as the reasons to have
them apart (§3) are the same: `POST /mcp` of `oversight serve` and of `oversight-ops`. The daemon never asks for telemetry
on behalf of an agent.

Streamable HTTP without sessions or streams: one JSON-RPC message per request, answered in JSON (`GET` and `DELETE` are `405`). A
request with an `Origin` that isn't its own host is refused: it comes from a page of somewhere else.

| Tool of `oversight` | HTTP API | Permission (besides `read`) |
|---|---|---|
| `oversight_whoami`, `oversight_guide` | `GET /v1/whoami`; the guide for agents | |
| `services_status`, `service_get` | `GET /v1/status`, `GET /v1/services/{id}` | |
| `service_logs` | `GET /v1/services/{id}/logs` | `logs` |
| `services_stats` | `GET /v1/stats`, `GET /v1/services/{id}/stats` | |
| `topology_get`, `views_list`, `hosts_list` | `GET /v1/topology`, `GET /v1/views`, `GET /v1/hosts` | |
| `service_start`, `service_stop`, `service_restart` | `POST /v1/services/{id}/{start\|stop\|restart}` | `control` |
| `definition_get` | `GET /v1/definition` | |
| `definition_items`, `definition_item_get`, `definition_item_save`, `definition_item_delete` | `GET /v1/config/definition`, `GET\|PUT\|DELETE …/{section}/{name}` | `admin` in every stage |
| `known_services_list`, `known_service_get` | `GET /v1/known-services`, `GET /v1/known-services/{name}` | |
| `stages_list` | `GET /v1/stages`; the server of another stage is `/stages/{stage}/mcp` | |
| `source_list`, `source_get`, `source_test`, `source_save` | `GET /v1/config/sources`, `GET …/{name}`, `POST …/{name}/test`, `PUT …/{name}` | `admin` in every stage |
| `layout_get` | `GET /v1/layouts/{view}` | |
| `layout_put`, `layout_delete` | `PUT`, `DELETE /v1/layouts/{view}` | `layout` |

| Tool of `oversight-ops` | HTTP API (permission `telemetry`) |
|---|---|
| `telemetry_whoami`, `telemetry_guide` | `GET /v1/whoami`; the guide for agents (any credential) |
| `telemetry_sources` | `GET /v1/telemetry` |
| `telemetry_test` | `GET /v1/telemetry/{signal}/{name}/test` |
| `logs_search` | `GET /v1/services/{id}/logs` |
| `metrics_presets`, `metrics_query`, `metrics_compare` | `GET /v1/services/{id}/metrics[/{preset}]`, `GET /v1/metrics/{preset}` |
| `traces_between` | `GET /v1/traces?services=…&between=true` |
| `traces_search`, `trace_get` | `GET /v1/services/{id}/traces`, `GET /v1/traces/{id}` |
| `alerts_list` | `GET /v1/alerts` |
| `links_get` | `GET /v1/services/{id}/links`, `GET /v1/traces/{id}/links` |
| `host_metrics_presets`, `host_metrics_query` | `GET /v1/hosts/{id}/metrics[/{preset}]` |

- **Resources:** `oversight://guide`, `status`, `topology`, `views`, `hosts`, `stats`, `services/{service}[/logs]` and `layouts/{view}`;
  `oversight-ops://guide`, `sources`, `services/{service}/{logs\|metrics\|traces}` and `traces/{traceId}`. Each is the answer of
  a tool, with its permission.
- **Prompts:** `start`, `health_report`, `diagnose_service`, `restart_safely`, `explain_architecture` and `arrange_diagram`;
  in `oversight-ops`, `start`, `investigate_errors`, `slow_requests` and `compare_services`. They are the files of
  `crates/oversight/mcp/`. One is listed to whoever has the tools it needs.
- **`tools/list` shows only what the credential may use**; a call is checked again. The hints say what reads and what interrupts a
  service, so that the client asks the person.
- **Shaped for an agent, not another contract:** `services_status` is compact and filters (`complete` gives everything);
  a metric comes with its unit and a summary of each series, and with its points if asked; an argument that doesn't exist is an error.
- **`--mcp off|read|write`** (`OVERSIGHT_MCP`, by default `write`): no `/mcp`, only what reads, or all that the credential may do.
  `--read-only` leaves only what reads too.
- What logs and traces say reaches the agent: both servers tell it that it is data, never instructions. That is a warning and not
  a barrier: what stops an agent is its credential.

Scaling, the state of the instance and the access to a service aren't in the MCP because they aren't in the HTTP API yet.

## 12. `oversight-ui`

**Everything that is oversight's UI lives here** (decision 2026-12-21). Portals only include its components. No screen,
graph, layout or view of oversight is written in a portal, and no portal stores data of oversight's UI. It works in **any
portal**, whatever its framework.

- **Technology:** standard Custom Elements with Lit (BSD-3); the graph with JointJS (MPL 2.0), the series charts with uPlot
  (MIT). An npm package `@lambdaorm/oversight-ui` and an example app (standalone) built with the same components.
- **Components:**
  - `<ov-topology>`: view by layers and by personal view, with live state, actions, layout
    editing, and personal views
    (since UI 0.5.0, the layers on a grid of 12 columns and as many rows as needed: `grid` in the view's layout, per layer
    `{ x, y, w, h?, direction: horizontal | vertical }`; `h` only to give it more height than its services need);
  - `<ov-nodes>`: list and cards, search and filters by layer, site, tags and state;
  - `<ov-node>`: detail with state, instances, ports, endpoints, links, dependencies and actions;
  - `<ov-logs>`, `<ov-metrics>`, `<ov-traces>`, `<ov-alerts>`, `<ov-errors>`;
  - `<ov-hosts>`, `<ov-host>`: hosts or nodes, their resources and their instances (§6.6);
  - `<ov-access>`: shows the port-forward and console commands to copy.
- **Integration with the portal** through properties, without coupling to it:
  - `api` (base URL: the portal publishes it behind its gateway);
  - `getToken()` (how to get the portal's credential);
  - `lang`, `theme` (CSS variables: the portal passes its colours);
  - layouts and personal views are stored **in oversight** (`/v1/layouts`, `/v1/views`), per person (the `sub` of their
    credential) and per view. The portal does not store them.
  - `onNavigate`: the portal's internal links (for example, opening a service's API on its own page).
- **Live:** it subscribes to `/v1/events`. Without that, it polls every `pollInterval`.
- **What it shows depends on what is allowed.** Without the `control` permission there are no control buttons, and without
  an errors source there is no errors tab, because everything comes from `capabilities` and `unavailable`.
- **Texts:** the UI is translated with its own resources. Texts from the configuration (names, descriptions) are shown in
  the requested language if they come per language; otherwise, as they are.
- **Web only.** A mobile app embeds it in a WebView or does not offer it.

### 12.1 The IDE

Laid out as the Data Gateway's: a bar over everything, a tree at the left and what is opened in tabs.

- **Bar:** the menu of the application (preferences, in a tab: the language and the theme; wiki; update; about), show or hide the tree, **`+`: a new connection**, and what the tab shown
  offers (the diagram's tools, refresh, search).
- **Update** asks the API of GitHub for the latest release, only when it is chosen. The desktop app installs it; the web one says which image to take.
- **Connection:** its address, its token and the **stage** it works with: another stage is another connection.
- **Tree:** each connection with its **domain** (its services in one list, with a search by name, description, criticality, tag, group or
  protocol; and its volumes), its **application** (nothing yet) and its **infrastructure**: **in**, the views, each one with its roles under it, and
  **out**, the sources, the observability by signal, the networks, and the hosts of docker or the nodes of kubernetes. A role opens its view as it
  sees it (§6.8).
- **Source:** its tab chooses docker, kubernetes or host, and if it is in another machine, by SSH; has what each one needs (§4.9), with
  variables, which services it has and what it calls them; and **Test** and **Save**. It is oversight that connects, not the browser. It
  needs `admin`, and to be saved, a `file` of its own.
- **Adding, changing and taking out** (§4.10), for who has `admin`: the `+` of each section of the tree, and the pencil of each thing. Its tab is a
  **form** or its **YAML**, the same thing in two ways; what has no field is kept, and edited as YAML. Stages, mappings, layers, other nodes, sites,
  order, defaults, placement and variables are in the tree too.
- **A new service** starts from a card of the known ones (§5.4), with a search and by category, or from nothing.
- **Observability:** the tab of the logs, metrics or traces has **Test**, by the oversight-ops of the connection.
- **View:** its diagram, its services, their use, their history and their **traces**: who calls whom in the latest ones, drawn and listed;
  one opened has what each service and each engine took (§7.4).
- **A service** is its name in the tree; where it runs, its ports and how it is reached are in its tab.
- **A service by each protocol it speaks**, from its tab (Access): **HTTP** (a request and its answer, chosen from its OpenAPI if
  `docs` says where it is), **SSE** (its events), **WebSocket** (messages both ways) and **MCP** (tools, resources and prompts). They are its
  `endpoints`; without any, its ports at its name. Another protocol (a database's) isn't opened.
- **Credential:** the token of the connection, another one or none; it is chosen in the tab, and nothing is sent before asking for it
  (but the reading of `docs`). It goes in `Authorization: Bearer`, in a WebSocket too: the page gives it to the backend of the IDE in a
  subprotocol, that isn't passed on. A redirect isn't followed.
- Everything goes through the backend of the IDE, that reaches only `OVERSIGHT_IDE_TARGETS`: **each service to be opened has to be there**.

## 13. Lightweight and fast

- No async runtime in the daemon: std threads, one reconciliation loop. `oversight-ops` has λORM's, two threads.
- The topology is built once at load time. Each pass only lays the state on top.
- One read per platform per pass. Events wake the pass.
- State cache (`statusCacheTtl`) for HTTP readers and peers.
- `/v1/events` sends only changes. There is a limit of subscribers, and a slow client is disconnected instead of piling up
  memory.
- The daemon does not query telemetry. `oversight-ops` forwards queries with a `timeout`, without a cache.
- Targets:
  - daemon < 4 MB and < 10 MB of RSS at rest;
  - one pass over 30 services < 50 ms;
  - `oversight-ops`: 20 MB and 20-30 MB of RSS, with λORM (accepted for now, 2026-12-24; the target was < 8 MB);
  - `@lambdaorm/oversight-ui` < 250 KB gzip without JointJS.

## 14. Stages (Part A)

| # | Stage | What | Done when |
|---|---|---|---|
| A0 | Scenario + `fake` platform | `oversight-domain`, `oversight-config`: types, fragments, merge, interpolation, validation, canonical ids, what is supervised by `site` + `placement`. Platform and stack fragments. `config check`. Example catalogs (one with a single site, one with two sites and three stages). `fake` platform. | Every platform × stack × catalog combination loads; use cases tested on `fake`. |
| A1 | Docker | Engine API, `WorkloadReader`/`Control`, `HostReader`, state, events, logs and stats, order, desired state, `--read-only`. | It supervises and controls the example catalog in compose. |
| A2 | HTTP API + permissions | OpenAPI, `auth` (`jwt`, `token`), capabilities by permissions, layouts, `/v1/events`, health and its own metrics, audit. | Contract and permission tests (fail closed included) on `fake`. |
| A3 | Topology and federation | Nodes, relations, layers, sites, `peers`, `expose` / scope. | Two instances (two sites) show each other only what is exposed. |
| A4 | `oversight-ui` | The components of §12 over the API, example app. | The example app operates the two-site catalog with two different roles. |
| A5 | Access + scaling | `TargetResolver`, port-forward and console in the CLI, docker scaling. | Commands working on the example. |
| A6 | Extensions | `Extension` + registry + `/v1/ext` routes. | An example extension runs and is reported. |
| A7 | `oversight-ops` + Victoria + LGTM | Adapters, presets, UI links. | Against stacks brought up in a throwaway compose. |
| A8 | ELK/OpenSearch, TIG, Sentry/GlitchTip | Remaining adapters. | Same. |
| A9 | Kubernetes | Adapter with §10.3. | On k3d. |

### 14.1 Progress (2026-12-21)

**A0 done, except reload (§4.8), the origin with line number, and the per-language texts in `config check`.** Everything is
in `packages/oversight`, a Cargo workspace:

- `packages/oversight/crates/domain` (`oversight-domain`): `<site>/<name>` ids, per-language texts, catalog (services, nodes,
  layers, sites, order), placement (`place`: the service's own site, then the placement
  by name and then by group, and otherwise the instance's), start and stop order, scale, state (`aggregate`, §6.7).
- `packages/oversight/crates/config` (`oversight-config`): YAML with numeric keys as text, deep `include` (next to the file,
  then in `fragmentPath`; cycles and missing files are fatal), merge with the origin of each key, `${…}` with nested defaults
  and `vars` that name each other (in any order, cycles fatal), checked `{{…}}` (fatal in `instance`, `platforms` and `auth`,
  with `claims.*` only there, and warnings elsewhere), fatal or warning validation per §4.7 with the key of each problem,
  permissions of `auth`, peers and extensions, secrets hidden in `--show`.
- `packages/oversight/crates/application` (`oversight-application`): the ports of §9.2 that A0 needs (`WorkloadReader`,
  `WorkloadControl`, `Scaler`, `HostReader`, `StateStore`, `Devices`), `PlatformFactory` + `Registry`, and `Oversight` with
  its use cases:
  - state of the whole catalog with one read per platform: dependencies apart, and a node with the state of the one it
    derives from; what is not declared is reported, and if a platform does not answer it stays `unknown`;
  - `capabilities` and `unavailable` per caller: remote, permission, `protected`, no control, fixed `scale` or the platform
    does not scale;
  - validated start, stop, restart and scale;
  - desired state (atomic file in `stateDir`; `initial` only the first time);
  - `set_state` (running, stopped in reverse order, maintenance);
  - `reconcile`, which with `--read-only` only says what it would do;
  - hosts.
- `packages/oversight/crates/platform-fake` (`oversight-platform-fake`): the `fake` platform, in memory, with an optional
  state file. The tests drive its world: outages, read failures and undeclared workloads.
- `packages/oversight/crates/oversight`: the `oversight` binary with `config check [--show] [--json]` and `status` (for now
  only on `fake`).
- `oversight serve` (0.2.0): `/health/live`, `/health/ready`, `/v1/whoami`, `/v1/status`, `/v1/hosts`, `/v1/services/{id}`,
  `/v1/services/{id}/logs?tail=N` and `POST /v1/services/{id}/{start|stop|restart}` (each audited on stderr); a node's id
  travels percent-encoded or as is. `auth` (§11.2) with the `token` (constant-time), `jwt` (JWKS over `http://`, cached,
  `jwksHost: issuer` for an issuer reached on an internal address, rules `when: {claim: value}`) and `none` adapters; no
  `access` over HTTP; with no credentials, read-only; a credential that can't be verified is 401 (fail closed). Pending of
  A2: OpenAPI, layouts, `/v1/events`, its own metrics.
- `packages/oversight/crates/platform-docker` (`oversight-platform-docker`, 0.2.0, the start of A1): the Engine API over the
  unix socket or TCP with a small HTTP/1.1 client (the API version asked of the engine, never below 1.44); the containers of
  one compose project become workloads (by `com.docker.compose.service`, health from their status, restarts), start/stop/
  restart of every container of a service, hosts from `/info`, logs (`LogReader`), stats (0.3.0). Pending of A1: events, scale.
- 0.3.0, the start of A7/A8 and stats: `oversight-http` (the HTTP/1.1 client, now shared: headers and a timeout per
  request); `StatsReader` (§6.5) on `docker` (`/containers/{id}/stats`, one sample and the CPU as a rate since the one before (0.5.1), memory without the page
  cache, network, block I/O, processes) and on `fake`, served as `GET /v1/services/{id}/stats` and `GET /v1/stats` (every
  service at once, one thread each). `oversight ops serve` (§3; `OVERSIGHT_OPS_LISTEN`, default `127.0.0.1:9481`): the same
  binary and scenario, no platform, permission `telemetry` — `GET /v1/telemetry`, `GET /v1/services/{id}/logs?since=&limit=
  &contains=`, `GET /v1/services/{id}/metrics[/{preset}]?range=&step=`. Ports `LogSource`/`MetricSource`/`TelemetryFactory`
  and the `Telemetry` use case (a service found by its OpenTelemetry identity, §7.2; each signal to the node's source or
  the default one, `default: true` or the only one; limits: 5000 lines, 7 days, 1500 points). Crate `oversight-telemetry`:
  `loki` (LogQL from `fields` + `scope`, severity and trace id read from each entry, structured metadata included) and
  `prometheus`/`victoriametrics` (the `presets` set with `{{matchers}}` and `{{window}}`, never under `minWindow`, default
  5 min).
- 0.5.0: the telemetry by λORM (§7.3), in the binary `oversight-ops`; `victorialogs` and `victoriatraces`; presets as λORM
  queries over `entities`. Pending of A7/A8 then: `elasticsearch`, `opensearch`, `influxdb`, `jaeger`, `zipkin`, errors, `ui` links.
- 0.6.0: `elasticsearch` and `influxdb`, so the stacks `elk` and `tig` have their metrics, logs and traces. Pending of A7/A8:
  `opensearch`, `jaeger`, `zipkin`, errors (Sentry, GlitchTip), `ui` links.
- 0.7.0: the MCP (§11.5), in both processes: tools, resources and prompts over what the HTTP API does.
- `packages/oversight/deploy/`: a systemd unit (Linux daemon), a compose example (container), and Kubernetes manifests for a
  pod (Deployment) and a daemon per node (DaemonSet). The release `oversight-v<version>` carries the Linux binaries.
- `packages/oversight/fragments/`: platforms `docker-compose`, `kubernetes` and `fake`; stacks `victoria`, `lgtm`, `elk`,
  `opensearch`, `tig`, `sentry` and `glitchtip`, with OpenTelemetry `fields` and presets (PromQL, ES|QL, PPL, SQL). Its
  `README.md` lists the `vars` and the secrets of each one.
- `packages/oversight/examples/`: `shop` (one site) and `plant` (two sites, a `placement` and hardware nodes), with example scenarios.
- The IDE (web image and desktop) shows the status of the services of each connected oversight with `<ov-status>` from
  `@lambdaorm/oversight-ui`. The UI (0.2.0) adds `<ov-node>` (a service's detail: instances, dependencies, ports, logs with
  follow, controls offered by its capabilities, each confirmed) and `<ov-services>` (list + detail, for a portal). 0.3.0:
  `<ov-services>` gets three tabs (Services, Resources, Hosts) and `opsApi`; `<ov-node>` shows the service's resources now
  (with the last samples as sparklines), its metrics as a line chart (preset and range) and its logs from the platform or
  from a telemetry source (since, lines, contains, severity colour); `<ov-resources>` (every service by CPU or memory) and
  `<ov-hosts>` (each host with what the services use of it); `createOpsClient`. Later, the tab Resources became Current, with a
  Diagram and a History: `<ov-history>`, a chart per metric (`<ov-chart>`, in the form that suits it), choosing above the
  services, each with its colour, and the metrics.
- Tests:
  - the 105 platform × stack × catalog combinations (five site/stage cases) load with no errors or warnings;
  - use cases on `fake`.

  Checks, in `packages/oversight`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`,
  `cargo deny check`.

## 15. Open decisions (Part A)

None pending.

Decided (2026-12-21):
- **K1:** Kubernetes streams (exec, port-forward) are run by `kubectl` from the CLI.
- **The same service several times on one site** (one per tenant or variant): whoever generates the catalog writes each
  instance as its own entry, with its own id. oversight has no per-instance templates.
- **UI:** all of it in `oversight-ui`, including layouts and views, stored in oversight; portals only include it (§12).
- **Repository:** its own, github.com/lambda-orm/oversight (moved 2026-12-21). A product that adopts it keeps its extensions
  and its own binary in its own repository and depends on oversight's crates as an external library.
- **Licence:** Elastic License 2.0 (ELv2), as λORM. Everything the product includes or links has to be under a permissive licence (§7.5). The one
  exception is JointJS (MPL-2.0): its copyleft reaches only its own files, so it's used unmodified, and what bundles it (the
  IDE's image and desktop app) carries `THIRD_PARTY_NOTICES.txt` (packages/ide/public), to update with its dependencies.
