# @lambdaorm/oversight-ui

oversight's UI as standard custom elements ([Lit](https://lit.dev)): they work in any portal, whatever its framework. The
portal includes them and gives them the API's URL, how to get a credential, the language and its colours; everything
else (what to show, what can be done) comes from the oversight API (docs/OVERSIGHT.md §12).

```bash
npm install @lambdaorm/oversight-ui
```

```html
<script type="module">
  import '@lambdaorm/oversight-ui'
  const status = document.querySelector('ov-status')
  status.getToken = () => sessionStorage.getItem('token')   // only if the API asks for one
</script>
<ov-status api="/oversight" lang="en" poll-interval="10000"></ov-status>
```

## Elements

| Element | Shows | Properties | Events |
| --- | --- | --- | --- |
| `<ov-status>` | The services of one oversight and their state, grouped by layer: replicas, required dependencies that are down, services not in the catalog, platform errors; search (`+` = and) | `api` (base URL, behind the portal's gateway), `getToken()`, `lang` (`en`, `es`), `pollInterval` / `poll-interval` (ms, `0` = never) | `ov-status` (the status), `ov-error` (`{ message, status }`), `ov-select` (the service clicked) |
| `<ov-node>` | One service, as a side panel (from 300 px): its state and its controls (start, restart, stop) offered by its capabilities, a disabled one saying why, each confirmed; and in tabs, what it uses now and its instances, its metrics (a chart each), logs (the platform's or a telemetry source's: since, lines, contains, follow), traces, alerts, relations and details | `api`, `opsApi` / `ops-api`, `getToken()`, `lang`, `serviceId` / `service-id`, `pollInterval`, `closable` | `ov-action` (`{ id, action }` done), `ov-select` (`{ id }`, a related service), `ov-error`, `ov-close` |
| `<ov-resources>` | Every supervised service by CPU or memory, with bars and the totals | `api`, `getToken()`, `lang`, `pollInterval`, `selected` | `ov-select` (`{ id }`), `ov-error` |
| `<ov-history>` | The history of the services, a chart per metric; above, the range, the services (each with its colour) and the metrics, all of them at first | `api` or `services` (ids), `opsApi`, `getToken()`, `lang`, `initial` (the ids drawn at first) | `ov-error` |
| `<ov-traces>` | The latest traces of a service or, without `serviceId`, of the ones of a view, with who calls whom; one opened, its spans in time | `opsApi`, `getToken()`, `lang`, `serviceId`, `traceId`, or `api` and `view`; `barless` | `ov-select`, `ov-error` |
| `<ov-alerts>` | The alerts that fire now, the most serious first: of a service or, without `serviceId`, of the ones of a view, and the ones of no known service; a tool that couldn't be read is said (oversight-ops 0.9.0) | `opsApi`, `getToken()`, `lang`, `serviceId`, or `api` and `view`; `pollInterval`, `barless` | `ov-select`, `ov-error` |
| `<ov-calls>` | Who calls whom in some traces, drawn | `calls`, `lang`, `colorOf(name)`, `picked` | `ov-call`, `ov-select` |
| `<ov-chart>` | One metric of several services over time: stacked areas, stacked columns, lines or a band per service, whichever suits it; the values at a time, and a table | `preset`, `series`, `colorOf(service)`, `dashed(service)`, `from`, `to` (unix seconds), `lang` | |
| `<ov-hosts>` | The hosts or nodes, their system, CPUs, memory and what the services use of them | `api`, `getToken()`, `lang`, `pollInterval` | `ov-error` |
| `<ov-topology>` | The services as a graph, a group per layer on a grid of 12 columns; with the permission `layout`, its edition: each group's place, size and direction (horizontal, vertical), by dragging or in a form | `api`, `getToken()`, `lang`, `pollInterval`, `view` (default `layers`), `selected`, `barless` (its tools only in the event) | `ov-select` (the service or `undefined`), `ov-tools` (what it offers now), `ov-error` |
| `<ov-toolbar>` | A bar with those tools, each always in its place, disabled when it doesn't apply; slot `start` for a brand | `tools`, `search`, `lang`, `only` (just the tools there are) | |
| `<ov-services>` | Tabs Services (`<ov-status>`), Diagram (`<ov-topology>`), Current (`<ov-resources>`), History (`<ov-history>`), Traces (`<ov-traces>`), Alerts (`<ov-alerts>`) and Hosts (`<ov-hosts>`), the picked service next to them (`<ov-node>`, whose width is dragged and remembered; stacked below 900 px): what a portal's Services screen needs | `api`, `opsApi`, `getToken()`, `lang`, `pollInterval`, `tab`, `view` (one of the scenario's; by default the first), `toolbar` (an `<ov-toolbar>` of the page, instead of its own) | those of the others, `ov-tab`, `ov-view` |

`api` is `oversight serve`'s base URL, `opsApi` `oversight ops serve`'s (without it, only the platform's logs and no
metrics).

## Theme

CSS variables on the element or any ancestor: `--ov-bg`, `--ov-fg`, `--ov-muted`, `--ov-border`, `--ov-accent`, `--ov-on-accent` (what is written on it),
`--ov-font`, and one per state: `--ov-running`, `--ov-starting`, `--ov-degraded`, `--ov-blocked`, `--ov-stopped`,
`--ov-missing`, `--ov-unknown`; the chart's series `--ov-series-1` … `--ov-series-6`;
the services in the history, `--ov-service-1` … `--ov-service-12` (from the 13th, the same ones, dashed).

## Also exported

`createClient(api, getToken)` (`status()`, `service(id)`, `logs(id, tail)`, `stats(id)`, `allStats()`, `hosts()`,
`act(id, op)`, `whoami()`, `live()`, `definition()`, `stages()`, `source(name)`, `testSource(name, source)`, `saveSource(name, source)`, `things()`, `thing(section, name)`, `saveThing(section, name, change)`, `deleteThing(section, name, file?)`, `toYaml(from)`, `knownServices({q, category, offset, limit})`, `knownService(name, as?)`), `createOpsClient(opsApi, getToken)` (`sources()`, `test(signal, name)`, `logs(id, {since, limit, contains})`,
`presets(id)`, `metric(id, preset, range)`), the types of the APIs (`Status`, `ServiceStatus`, `InstanceStats`, `Series`, …)
and the pure helpers the elements use (`textOf`, `byLayer`, `matches`, `missingDependencies`, `countByState`, `formatBytes`,
`formatValue`, `presetUnit`, `totalOf`, `rankStats`, `bounds`, `pathOf`).

## Development

```bash
corepack pnpm --filter @lambdaorm/oversight-ui run dist   # typecheck, tests (node --test), build into dist/
```
