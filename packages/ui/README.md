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

| `<ov-node>` | One service: its state, layer, group, class, platform, instances (health, restarts, networks), dependencies, ports and logs (tail, follow); its controls (start, stop, restart) offered by its capabilities, a disabled one saying why, each confirmed | `api`, `getToken()`, `lang`, `node` (the id), `closable` | `ov-action` (`{ id, op }` done), `ov-error`, `ov-close` |
| `<ov-services>` | `<ov-status>` and `<ov-node>` side by side (stacked below 900 px): what a portal's Services screen needs | `api`, `getToken()`, `lang`, `pollInterval` | those of both |

The rest of §12 (`<ov-topology>`, `<ov-hosts>`, metrics, traces) comes with the API that serves them.

## Theme

CSS variables on the element or any ancestor: `--ov-bg`, `--ov-fg`, `--ov-muted`, `--ov-border`, `--ov-accent`,
`--ov-font`, and one per state: `--ov-running`, `--ov-starting`, `--ov-degraded`, `--ov-blocked`, `--ov-stopped`,
`--ov-missing`, `--ov-unknown`.

## Also exported

`createClient(api, getToken)` (`status()`, `service(id)`, `logs(id, tail)`, `act(id, op)`, `whoami()`, `live()`), the types of the API (`Status`, `ServiceStatus`, …) and the pure
helpers the elements use (`textOf`, `byLayer`, `matches`, `missingDependencies`, `countByState`).

## Development

```bash
corepack pnpm --filter @lambdaorm/oversight-ui run dist   # typecheck, tests (node --test), build into dist/
```
