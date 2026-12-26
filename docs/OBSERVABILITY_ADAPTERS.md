# Observability adapters: what each tool needs

Analysis of 2026-12-26 of twelve open source tools, for oversight to read them. It completes docs/OVERSIGHT.md §7. **All of it is built but the
`ui` links**: phase 1 in oversight 0.8.0; phases 2, 3 and 4 in the next one, over λORM 0.3.3.

**Tried** means: the tool in a container, the same service (20 traces of two spans, 20 logs, a counter) sent by OTLP, and asked by its
API; "with today's adapter", by `oversight-ops` 0.8.0 with only its configuration changed. The rest is from its documentation, and says so.

## Summary

What each one gives and with which adapter.

| Tool | What it is to oversight | Metrics | Logs | Traces | Alerts |
|---|---|---|---|---|---|
| Prometheus | store | `prometheus` | — | — | by Alertmanager |
| Jaeger | store | — | — | `jaeger` | — |
| OpenSearch | store | of Prometheus, next to it | `opensearch` | `opensearch` | its plugin, not read |
| GreptimeDB | store | `prometheus` | `greptimedb` | `jaeger` | — |
| OpenObserve | store and UI | `prometheus` | `openobserve` | `openobserve` | its API, not read |
| Quickwit | store | — (it has none) | `quickwit` | `jaeger` | — |
| SigNoz | store and UI | `prometheus` | `signoz` | `signoz` | `signoz` |
| Netdata | store of hosts and containers | `netdata` | — | — | `netdata` |
| Zabbix | store of hosts and alerts | `zabbix` | — | — | `zabbix` |
| Alertmanager | alerts | — | — | — | `alertmanager` |
| Grafana | UI and alerts | — | — | — | `alertmanager` |
| Uptime Kuma | availability | by Prometheus, that scrapes it | — | — | — |
| Perses | UI | — | — | — | — |
| Vector | pipeline: a service of the domain | — | — | — | — |

## What was tried before building

| Tool, version | Today's adapter | What happened |
|---|---|---|
| GreptimeDB 1.3.3 | `prometheus`, `url: …/v1/prometheus` | **The rate of the counter, right.** |
| OpenObserve | `prometheus`, `url: …/api/default/prometheus` | `400 Invalid time format`: it refuses `step=15.000`, that λORM writes; `step=15` answers. |
| Quickwit 0.9.3 | `elasticsearch`, `url: …/api/v1/_elastic` | `400 field does not exist: service_name.keyword`: λORM's dialect also looks in `<field>.keyword`, and Quickwit refuses a field it doesn't have. |
| OpenSearch 3.10.1 | `elasticsearch` | It answers, without rows: the columns are not called as the adapter expects. |

Besides:

- **OpenSearch**: the Collector's `elasticsearch` exporter refuses it ("the server is not Elasticsearch"). It is written with the `opensearch`
  exporter, that names the columns in its way (`body`, `severity.text`, `traceId`, `startTime`, `resource.service.name`), leaves
  `@timestamp` of the spans in the year 1 (the time is `startTime`), and was used for logs and traces only.
- **GreptimeDB**: OTLP only in protobuf. It makes the tables `opentelemetry_logs` and `opentelemetry_traces`, and one by metric.
- **Quickwit**: OTLP of logs and traces only in protobuf; metrics, `404`.
- **The Jaeger API** answers in Quickwit (`/api/v1/<index>/jaeger/api/…`) and in GreptimeDB (`/v1/jaeger/api/…`), with the same form.
- **OpenObserve**: OTLP in JSON or protobuf. Logs and traces by SQL in `POST /api/{org}/_search?type=logs|traces`; it also says who each span calls.
- **Netdata**: data by chart, alarms and Prometheus' format answer without a credential. It is of hosts and containers; it brings a plugin for OpenTelemetry, not tried.
- **Uptime Kuma**: `/metrics` in Prometheus' format, `401` without its API key. It has no stable API to read.
- **Alertmanager**: `GET /api/v2/alerts`. **Perses**: a REST API of its dashboards, without data of its own.

Not tried then, from their documentation:

- **SigNoz**: `POST /api/v5/query_range` with a `SIGNOZ-API-KEY`, for the three signals; PromQL at `/prometheus/api/v1/…`. The former v3, v4
  and `/api/v1/query*` go away on 2027-02-03: only v5 is worth it. Its tables in ClickHouse are internal, and λORM has no dialect for it: by the API.
- **Zabbix**: JSON-RPC (`item.get`, `history.get`, `problem.get`) with an API token. It isn't of OpenTelemetry: a host has to be found by its name
  or its tags. 8.0 adds items of telemetry.
- **Vector**: its OpenTelemetry source takes logs and traces. It keeps nothing, so there is nothing to ask it for.

## What building it taught

- **Jaeger 2.23 has no classic search any more** (`/api/traces?service=…` is `404`), only `/api/v3`, that answers in OTLP; Quickwit and GreptimeDB have only
  the classic one. The adapter speaks both. With the same traces, the three say the same.
- A search doesn't say everything: Quickwit gives only the root of each trace, that may be of another service, and GreptimeDB doesn't say the resource of each one. The adapter then reads the trace whole.
- **OpenSearch needed a pipeline in 0.8.0, and no longer does.** `resource: {"service.name": …}` is a key with dots inside of an object; λORM 0.3.3 reads it.
- GreptimeDB keeps few attributes of the resource with its metrics: `host.name` has to be asked for in a header. Its PromQL can't rename
  a series, so the network of the containers, that adds up several metrics, has no data there.

- **Netdata** says each container by the name of docker, not by the service: `netdataBefore` and `netdataAfter` are what goes around the service's name
  (`shop-` and `-1` in Compose). To see the network of the containers it has to run in the network of the host.
- **Zabbix** has no container presets here: its items are of a host. What is older than a day is read from its trends. Its network shows up when its hourly discovery has run.
- **SigNoz**: only v5 of its API is used, and the values go in `variables`, never inside of the text of the filter. Its PromQL keeps the dots of the names
  (`http.server.duration.bucket`), so λORM 0.3.3 also knows a histogram by `.bucket`. The network of the containers can't be asked for.
- **The configuration has its own list of adapters**: one that is in the binary and not there is left out with a warning. A test compares both.

## How they fit

The three ports of oversight stay as they are (`LogSource`, `MetricSource`, `TraceSource`): a store is a factory more in the
registry of `oversight-ops`, and its fragment in `fragments/stacks`. What is new is small:

1. **`jaeger`, a `TraceSource` by the Jaeger HTTP API.** One adapter for Jaeger, Quickwit and GreptimeDB. There is no language to
   translate, only a REST API, so it goes straight over `oversight-http`, without λORM.
2. **`opensearch`, a store of rows more**, with the names of the columns of its exporter, as the ones there were have theirs.
3. **`AlertSource`, a new port**: the alerts firing now, each with its service, its severity, since when and its link. Adapters: `alertmanager`,
   then Grafana, OpenObserve, SigNoz, Netdata and Zabbix. An alert is of a service by the same identity as its telemetry (§7.2). oversight
   reads them, it doesn't define them: the rules stay in each tool. It is seen in the tree, the diagram and the service's tab.
4. **`ui` links** (§7.1): the block is read, and no link to a service is built yet. Grafana, Perses, OpenObserve, SigNoz and OpenSearch Dashboards need
   only a template of the URL, not an adapter each.

In λORM 0.3.3, that is where the languages are (§7.3): the `step` without decimals, for OpenObserve; the dialect of Quickwit, without `.keyword`; a column
inside of an object, for OpenSearch; and SQL over HTTP for OpenObserve and GreptimeDB. It already had `GreptimeDB` by MySQL's protocol, that would
have brought that driver into `oversight-ops`, and another port to open.

## Phases

| Phase | What | It gives |
|---|---|---|
| 1, **built** | `jaeger`; `opensearch`; the fragment of `greptimedb` (metrics and traces) | Jaeger, OpenSearch and the traces of Quickwit; GreptimeDB without logs. **Without touching λORM** |
| 2, **built** | λORM 0.3.3; `openobserve`, `quickwit`, logs of `greptimedb` | The four stores, whole |
| 3, **built** | `AlertSource` with `alertmanager`, also for Grafana; its tab in the UI and the IDE | Alerts by service |
| 4, **built** | `signoz`, `netdata`, `zabbix` | The rest |
| 5 | The `ui` links | The way from a service to each tool |

Uptime Kuma, once Prometheus scrapes it, needs only an entity and a preset; Vector, a service in the `domain`.

Each one has its test against the real tool, with the version fixed. A lab of each one (`lab/stacks/<name>`), as the five there are, is still to be made.

## Metrics are not called the same

The presets read the metrics by their name (`fragments/mappings`). The same counter was `http_requests_total` in GreptimeDB and
`http_requests` in OpenObserve: each store needs its mapping, even those that speak PromQL.

## Licences

oversight speaks to each one by HTTP and distributes none (§7.5). Two of the comparison that was the start of this are different today:
**Quickwit is Apache 2.0** (not AGPLv3), and **SigNoz is MIT** outside its `ee/` and `cmd/enterprise/` folders (not Apache 2.0).

## Sources

[OpenObserve, traces](https://openobserve.ai/docs/reference/api/traces/) ·
[OpenObserve, search](https://openobserve.ai/docs/reference/api/search/) ·
[SigNoz, migration to v5](https://signoz.io/docs/migrate-query-range-api-v3-v4-to-v5/) ·
[SigNoz, traces API](https://signoz.io/docs/apm-and-distributed-tracing/traces-api/) ·
[Zabbix, API](https://www.zabbix.com/documentation/7.0/en/manual/api) ·
[Zabbix, changes to 8.0](https://www.zabbix.com/documentation/8.0/en/manual/api/changes) ·
[Vector, OpenTelemetry source](https://vector.dev/docs/reference/configuration/sources/opentelemetry)
