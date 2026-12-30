# Changelog

### 0.10.1 (2026-12-30)

- The package has its `LICENSE` and `THIRD_PARTY_NOTICES.txt`, the licence of the Lucide icons it includes.

### 0.10.0 (2026-12-28)

- **What a role sees of each service** (oversight 0.11.0): `<ov-node>` has only the tabs of what is seen of it (metrics, logs, traces, alerts) and what it uses
  only if it is seen too; `<ov-history>`, `<ov-traces>` and `<ov-alerts>` ask only for the services whose metrics, traces or alerts are seen. `ServiceStatus.sees`,
  the type `Aspect` and `seesOf()`. With an older oversight, everything, as before.
- `<ov-node>`: `look`, the `view/role` it is looked at from; the client's `service()` takes it too. `<ov-services>`: `pinnedRole`, without the picker of the role.

### 0.9.0 (2026-12-27)

- `<ov-topology>`: takes its colors again when the theme of the page changes. `--ov-on-accent`: what is written over the accent (white by default).
- The client: `things()`, `thing()`, `saveThing()`, `deleteThing()` and `toYaml()`, to change the definition, and `knownServices()` and `knownService()`; their
  types (oversight 0.10.0).
- `<ov-topology>`: the diagram takes the room there is down to the bottom of the window, or of what scrolls it, also as it changes (it was 70% of the window).
  `--ov-topology-height` still gives it another. `<ov-calls>`: the whole width.
- `<ov-services>`: a view as one of its roles sees it, `viewRole` and a picker next to the view; the event `ov-role`. `view` of the other elements may be
  `view/role`. The client: `whoami()` has `roles`; types `ViewRole` and `Whoami` (oversight 0.10.0).
- `<ov-node>` and `<ov-traces>`: links to the tools of telemetry (Grafana, Kibana…), already on the service, in the range that is seen, or on the open trace. The
  client: `links()` and `traceLinks()` in the one of oversight-ops; types `Signal` and `ToolLink` (it needs the next oversight-ops; with an older one, none).
- `<ov-alerts>`: without the labels Grafana keeps for itself.

### 0.8.0 (2026-12-27)

- `<ov-alerts>`: the alerts that fire now, of a service or of the ones of a view; a tab Alerts in `<ov-services>` and, if there is a source of them, in
  `<ov-node>`. The client: `alerts()` in the one of oversight-ops, and `test('alerts', …)`; types `Alert` and `Alerts` (oversight-ops 0.9.0).

### 0.7.0 (2026-12-26)

- `<ov-services>`: a tab Traces, who calls whom among the services of the view and their latest traces; `<ov-traces>` with `api` and `view` in the
  place of `serviceId`; and `<ov-calls>`, the drawing (oversight-ops 0.8.0). In a trace, the calls to a database are seen as its own.
- `<ov-node>`: `entries` and the event `ov-open`, how the page opens the service (in Summary); where it runs, by source; a service that isn't in
  the stage says so (oversight 0.8.0).
- `<ov-services>`: `pinned` (one view, without the picker), `tabs` (which ones there are), `load()` and `unsaved`, for a page with tabs of its own.
- `<ov-node>`: in Details, the service's volumes and the networks of the scenario it belongs to.
- `<ov-hosts>`: `host`, only that one (`<platform>/<name>`).
- `<ov-status>`: the layers by their title and the services' descriptions in the language of the page (oversight 0.8.0).
- `<ov-status>`, `<ov-services>`: `flat`, the services in one list, without grouping; and their criticality in a column, if they have it. The
  search finds by group and criticality too.
- The client: `definition()`, `stages()`, `source()`, `testSource()`, `saveSource()`, and `test()` in the one of oversight-ops; types
  `Definition`, `SignalInfo`, `StageInfo`, `Source`, `SourceInfo`, `SourceConfig`, `SourceTest`, `Endpoint` and `View`.
- `<ov-node>`: the tab Details begins with the service's information: repository, web site, wiki, license, protocols and tags, the ones it
  has (oversight 0.8.0). The search of the list finds by protocol too.

### 0.6.0 (2026-12-26)

- `<ov-services>`: with several views in the scenario (oversight with `/v1/views`), one is picked at the right of the tabs, and every
  tab but Hosts has only its services, by its groups. Property `view`, event `ov-view`. With an older oversight, as before.
- `<ov-status>`, `<ov-resources>`, `<ov-history>`: property `view`. `<ov-topology>` draws only what its `view` shows.
- The client: `views()`, and the view in `status`, `allStats` and `topology`.

### 0.5.0 (2026-12-25)

- `<ov-services>`: the tab Resources is Current (`tab="current"`; `resources` still opens it), and there is a new one, History.
- `<ov-history>`: a chart per metric instead of one at a time, with the range, the services and the metrics to choose
  above (all of them at first). Each service has its colour, the same in the list and in every chart; without `services`,
  it takes the supervised ones from `api`. `<ov-resources>` doesn't include it any more, and
  its table no longer runs over the detail of a service. A first reading without CPU is repeated in a second.
- `<ov-chart>`: a metric of several services in the form that suits it: stacked areas (CPU, memory), stacked columns
  (requests, errors), lines (latency, I/O) or a band per service (up or down); every value at a time with the pointer or
  the arrow keys, and a table. Theme: `--ov-service-1` … `--ov-service-12`.
- `<ov-status>`: one table with a group per layer, so the state and the replicas line up from one layer to the next.
- `<ov-topology>`: the groups go on a grid of 12 columns and as many rows as needed, each one with its place, its size and
  its services side by side (horizontal) or one under another (vertical). They are edited by dragging or in a form, with
  undo and redo, and saved in the view's layout (`grid`). A layout saved before, with places and no grid, is drawn as it
  was. A link over other services of its line goes round them. The PNG is downloaded again in the oversight IDE.
- `<ov-node>`: a side panel that reads well from 300 px, with its name, state and controls always in sight and six tabs:
  Summary, Metrics (every one of them, a chart each), Logs, Traces, Relations (what it depends on and what uses it; a click
  goes there: `ov-select`) and Details. Only the open tab is asked for. `<ov-traces>` fits in it.
- `<ov-services>`: the detail is 400 px wide at first, and is sized by dragging its border (or with ← →; double-click puts
  it back); the browser remembers it. Its height: `--ov-detail-height`.
- `<ov-toolbar>`: a bar with the tools of what is shown (edit, save, undo, zoom, PNG, refresh, search), always in the same
  place. `<ov-services>` has it above its tabs, or uses the one of the page (`toolbar`). `barless` on `<ov-status>`,
  `<ov-resources>`, `<ov-history>` and `<ov-topology>` leaves their own tools out.

### 0.4.0 (2026-12-23)

- `<ov-topology>` (the scenario's diagram, JointJS), `<ov-traces>` and `<ov-history>`; `<ov-services>`, `<ov-node>`,
  `<ov-resources>` and `<ov-hosts>` use them.
- Licence: from MIT to Elastic License 2.0.

### 0.3.0 (2026-12-21)

- `<ov-services>`: tabs Services, Resources and Hosts; `opsApi` (attribute `ops-api`) for logs and metrics.
- `<ov-node>`: resources now (CPU, memory, network, disk, processes; sparklines of the last samples), metrics as a line
  chart (preset, range), logs from the platform or a telemetry source (since, lines, contains; severity colour).
- `<ov-resources>` (every service by CPU or memory) and `<ov-hosts>` (hosts and what the services use of them).
- `createOpsClient`; `createClient` gets `stats`, `allStats`, `hosts`; helpers `formatBytes`, `formatValue`, `presetUnit`…

### 0.2.0 (2026-12-21)

- `<ov-node>`: a service's detail with its instances, dependencies, ports and logs (tail, follow), and its controls
  (offered by its capabilities, a disabled one says why, each confirmed).
- `<ov-services>`: the list and the detail side by side, for a portal; `<ov-status>` marks the selected service.
- `createClient`: `service`, `logs`, `act`, `whoami`; ids percent-encoded. Published on npm (`publishConfig.access public`).

### 0.1.0 (2026-12-21)

First version: `<ov-status>` (the services of one oversight by layer, their state, replicas and missing
dependencies; search; English and Spanish; themable), `createClient` and the API's types.
