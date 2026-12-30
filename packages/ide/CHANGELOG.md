# Changelog

### 0.8.1 (2026-12-30)

- oversight-ui 0.10.1.
- The image and the desktop app have the licence of the IDE, `LICENSE.txt`, next to `THIRD_PARTY_NOTICES.txt`.

### 0.8.0 (2026-12-28)

- oversight-ui 0.10.0.

- **The tree by domain, application and infrastructure**, and the infrastructure by its two sides: **in**, who looks (the views, each one with its roles under it),
  and **out**, what oversight reaches (sources, stages, observability, networks, mappings, hosts). There is nothing in the application yet.
- **A role opens its view as it sees it**, and a service has only what that role sees of it. In the form of a view, what each role sees: `logs`, `metrics`,
  `traces`, `alerts`, `resources`, of all its services or of one of them. It needs oversight 0.11.0.

### 0.7.1 (2026-12-27)

- **The preferences open in a tab**, as in the Data Gateway's IDE: they were a window over the page.

### 0.7.0 (2026-12-27)

- oversight-ui 0.9.0. It needs oversight 0.10.0 for the definition, the known services, the roles and the links.

- **All that the YAML defines can be added, changed and taken out** from the tree: services, volumes, nodes, layers, sites, sources, stages, observability,
  networks, mappings, views… Each one in a form or as YAML. It needs oversight 0.10.0 and a credential with `admin`.
- **The look of the Data Gateway's IDE**: its tree (the connections, each one with what can be done with a row when it is looked at) and its **themes**, with a
  preview of each one, or the one of the system.
- **Update** in the menu: the latest version and how to take it; the desktop app installs it. And the **Wiki**.
- **A new service starts from the known ones**, in cards with a search: PostgreSQL, Kafka, Keycloak, Grafana…
- **The diagram of a view takes the whole tab.**
- **A view as each of its roles sees it**, with a picker in its tab.
- **From each service to the tool**: its metrics, its logs, its traces and each trace open in Grafana, VMUI, Jaeger, Kibana… already on it.
- The alerts of Grafana, without its internal labels.

### 0.6.0 (2026-12-27)

- oversight-ui 0.8.0. It needs oversight 0.9.0 for the alerts.
- **The alerts that fire now**, in a tab of the services and of each view, and in the one of each service: of Alertmanager, Grafana, SigNoz, Netdata or
  Zabbix. A button to try each store of alerts.

### 0.5.0 (2026-12-26)

- oversight-ui 0.7.0. It needs oversight 0.8.0 for the stages, the sources and the traces between services.
- **A tree at the left and tabs**, as the Data Gateway's IDE: each connection with its domain (services in one list, with a
  search, and volumes), its infrastructure (sources, observability, networks, and hosts or nodes of kubernetes) and its views. The open tabs, what is folded and the width of the tree are remembered.
- **The traces between services**, in a tab of each view: who calls whom, how long it takes and where it fails.
- **A connection has its stage**: the environment it works with.
- **Each source is configured in a tab**: docker, kubernetes or a host, by SSH if it is another machine, with variables, the services it has, a
  button to try the connection and another to save it.
- **A button to try each store** of logs, metrics and traces.
- The criticality of each service, in the list and its details.
- **`+` in the bar: a new connection.** A connection can be edited. The language and the theme are in the preferences, in the menu of the application.
- **A service is opened by each protocol it speaks**, from its tab: HTTP (with its OpenAPI), SSE, WebSocket and MCP, with the token of the
  connection, another one or none. The backend proxies WebSockets, only from its own page. Its services have to be in `OVERSIGHT_IDE_TARGETS`.
- A service's Details begin with its repository, web site, wiki, license, protocols and tags.

### 0.4.0 (2026-12-26)

- oversight-ui 0.6.0.
- The views of the scenario: one is picked at the right of the tabs, and what is seen is of it.
- Desktop: macOS is built apart from Linux and Windows, and tells of a new version only when its files are out.

### 0.3.0 (2026-12-25)

- oversight-ui 0.5.0.
- The tab Resources is Current, and the new tab History shows a chart per metric, with the services and the metrics to
  choose above.
- A bar over everything, as in the Data Gateway's IDE: the tools of the diagram, refresh and search; it hides the
  connections too.
- A service's detail is a narrow panel that can be sized, with six tabs: Summary, Metrics, Logs, Traces, Relations, Details.
- The diagram's groups are arranged on a grid of 12 columns, horizontal or vertical.

### 0.2.0

- Each connection shows `<ov-services>` (oversight-ui 0.3.0): services, resources and hosts; a service's detail with its
  actions, resources, ports and dependencies.
- A connection may name its oversight-ops (optional): the detail then shows the service's logs and metrics.
- `THIRD_PARTY_NOTICES.txt`: the licences of what the bundle includes (JointJS, Lit), in the image and the desktop app.

### 0.1.0 (2026-12-21)

First version: connections to oversight daemons kept in the browser, the status of each one with `<ov-status>` and the
detail of a service; English and Spanish, light and dark; the web image and the desktop app (Linux, Windows, macOS).
