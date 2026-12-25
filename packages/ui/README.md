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
| `<ov-node>` | One service: its state, layer, group, class, platform, what it uses now (CPU, memory, network, disk, processes, with sparklines), its metrics (a preset over a range, line chart), instances, dependencies, ports and logs — the platform's or a telemetry source's (since, lines, contains, follow); its controls (start, stop, restart) offered by its capabilities, a disabled one saying why, each confirmed | `api`, `opsApi` / `ops-api`, `getToken()`, `lang`, `serviceId` / `service-id`, `closable` | `ov-action` (`{ id, action }` done), `ov-error`, `ov-close` |
| `<ov-resources>` | Every supervised service by CPU or memory, with bars and the totals | `api`, `getToken()`, `lang`, `pollInterval`, `selected` | `ov-select` (`{ id }`), `ov-error` |
| `<ov-history>` | The history of the services, a chart per metric; above, the range, the services (each with its colour) and the metrics, all of them at first | `api` or `services` (ids), `opsApi`, `getToken()`, `lang`, `initial` (the ids drawn at first) | `ov-error` |
| `<ov-chart>` | One metric of several services over time: stacked areas, stacked columns, lines or a band per service, whichever suits it; the values at a time, and a table | `preset`, `series`, `colorOf(service)`, `dashed(service)`, `from`, `to` (unix seconds), `lang` | |
| `<ov-hosts>` | The hosts or nodes, their system, CPUs, memory and what the services use of them | `api`, `getToken()`, `lang`, `pollInterval` | `ov-error` |
| `<ov-services>` | Tabs Services (`<ov-status>`), Diagram (`<ov-topology>`), Current (`<ov-resources>`), History (`<ov-history>`) and Hosts (`<ov-hosts>`), the picked service next to them (`<ov-node>`; stacked below 900 px): what a portal's Services screen needs | `api`, `opsApi`, `getToken()`, `lang`, `pollInterval`, `tab` | those of the others, `ov-tab` |

`api` is `oversight serve`'s base URL, `opsApi` `oversight ops serve`'s (without it, only the platform's logs and no
metrics). The rest of §12 (`<ov-topology>`, traces) comes with the API that serves them.

## Theme

CSS variables on the element or any ancestor: `--ov-bg`, `--ov-fg`, `--ov-muted`, `--ov-border`, `--ov-accent`,
`--ov-font`, and one per state: `--ov-running`, `--ov-starting`, `--ov-degraded`, `--ov-blocked`, `--ov-stopped`,
`--ov-missing`, `--ov-unknown`; the chart's series `--ov-series-1` … `--ov-series-6`;
the services in the history, `--ov-service-1` … `--ov-service-12` (from the 13th, the same ones, dashed).

## Also exported

`createClient(api, getToken)` (`status()`, `service(id)`, `logs(id, tail)`, `stats(id)`, `allStats()`, `hosts()`,
`act(id, op)`, `whoami()`, `live()`), `createOpsClient(opsApi, getToken)` (`sources()`, `logs(id, {since, limit, contains})`,
`presets(id)`, `metric(id, preset, range)`), the types of the APIs (`Status`, `ServiceStatus`, `InstanceStats`, `Series`, …)
and the pure helpers the elements use (`textOf`, `byLayer`, `matches`, `missingDependencies`, `countByState`, `formatBytes`,
`formatValue`, `presetUnit`, `totalOf`, `rankStats`, `bounds`, `pathOf`).

## Development

```bash
corepack pnpm --filter @lambdaorm/oversight-ui run dist   # typecheck, tests (node --test), build into dist/
```
