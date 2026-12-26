# Distribution fragments

What oversight ships so a scenario takes a few lines (docs/OVERSIGHT.md §4.2): a scenario includes **one platform**, **one
telemetry stack** and **one catalog**, and states its `instance` and its `vars`.

```yaml
version: 1
include: [platforms/docker-compose.yaml, stacks/victoria.yaml, catalog.yaml]
vars: { composeProject: shop }
instance: { name: shop, site: main }
```

They are looked up next to the scenario and, if not there, in `instance.fragmentPath` (default `/etc/oversight/fragments`).

| Fragment | Vars (with their default) | Secrets (environment) |
|---|---|---|
| `platforms/docker-compose.yaml` | `dockerEndpoint` (`unix:///var/run/docker.sock`), `composeProject`, `composeDir` (empty) | — |
| `platforms/kubernetes.yaml` | `kubeconfig` (`~/.kube/config`), `kubeContext` (empty), `namespace` (`default`) | — |
| `platforms/fake.yaml` | `fakeState` (empty: everything running) | — |
| `stacks/victoria.yaml` | `victoriametricsUrl`, `victorialogsUrl`, `victoriatracesUrl`, `vmuiUrl` | — |
| `stacks/lgtm.yaml` | `prometheusUrl`, `lokiUrl`, `tempoUrl`, `grafanaUrl`, `grafanaOrg` (1), `lgtmTenant` (empty) | — |
| `stacks/elk.yaml` | `elasticsearchUrl`, `kibanaUrl`, `elasticsearchUser` (empty) | `elasticsearchPassword` or `elasticsearchApiKey` (empty) |
| `stacks/opensearch.yaml` | `opensearchUrl`, `prometheusUrl`, `dashboardsUrl`, `opensearchUser` (empty) | `opensearchPassword` (empty) |
| `stacks/greptimedb.yaml` | `greptimedbUrl` | `greptimedbAuthorization` (empty: `Basic …`) |
| `stacks/tig.yaml` | `influxdbUrl`, `influxdbDatabase` (`telemetry`), `grafanaUrl` | `influxdbToken` (empty) |
| `stacks/sentry.yaml` | `sentryUrl`, `sentryOrg` | `SENTRY_TOKEN` |
| `stacks/glitchtip.yaml` | `glitchtipUrl`, `glitchtipOrg` | `GLITCHTIP_TOKEN` |

A platform is one of `infrastructure.sources` and a stack the `infrastructure.observability` of docs/OVERSIGHT.md §4.9: `logs`,
`metrics`, `traces` (and `errors`, and `ui` for the links). A scenario that includes one changes a part of it by saying only that
part (`observability: { logs: { url: … } }`); with another `adapter`, that signal is all its own. Without `logs`, the ones of
the platform are shown. `mappings/otel.yaml` has the names of the metrics that `victoria` and `lgtm` share: it is included by them.

Services are identified in the telemetry by their OpenTelemetry attributes (§7.2): `service.name` (by default the service's
name, `{{service}}`), `service.namespace`, `deployment.environment.name`. `fields` says what each one is called in the
backend. In `lgtm` and `victoria` the presets are λORM queries over `entities`, with `{{matchers}}` in their filter; in
`elk` and `tig` too, with what is done with their rows (§7.1); in the
stacks without an adapter yet, the backend's language with `{{filter}}` (KQL, SQL) and `{{window}}`.

## What a store needs before

**OpenSearch**, once, before the first document (`setup/opensearch`): a pipeline that also writes what is inside of `resource`, `attributes`,
`status` and `severity` as columns, and gives each span its time; and the template that uses it. The document keeps what it had.

```bash
curl -XPUT $OPENSEARCH/_ingest/pipeline/oversight -H 'content-type: application/json' -d @setup/opensearch/pipeline.json
curl -XPUT $OPENSEARCH/_index_template/oversight  -H 'content-type: application/json' -d @setup/opensearch/template.json
```

An index there was before isn't changed: it is seen from its next one on.

**GreptimeDB**, in the headers of the Collector's exporters:

```yaml
exporters:
  otlphttp/greptimedb:                     # metrics
    endpoint: http://greptimedb:4000/v1/otlp
    headers: { x-greptime-otlp-metric-promote-resource-attrs: "service.name;service.namespace;deployment.environment.name;host.name" }
  otlphttp/greptimedb-traces:
    endpoint: http://greptimedb:4000/v1/otlp
    headers: { x-greptime-pipeline-name: greptime_trace_v1 }
```
