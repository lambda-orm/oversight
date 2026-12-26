# Examples

Scenarios to copy from. A scenario is fragments joined by `include` (docs/OVERSIGHT.md §4): one platform, one telemetry
stack, one catalog, plus the instance. The platform and stack fragments are in [`../fragments`](../fragments/README.md).
Every file here is loaded by the tests (`crates/config/tests/distribution.rs`): they load without errors or warnings.

| Folder | What it shows |
| --- | --- |
| [`definition/`](definition) | **Start here.** A whole definition by `domain` and `infrastructure` (docs/OVERSIGHT.md §4.9): the sources where the services run and two stages, where their logs, metrics and traces are, and two views, each in its file. On the `fake` platform: try it without containers. |
| [`shop/`](shop) | A web shop on one site: `catalog.yaml` (proxy, web, api, worker, postgres, redis, backup and an external payment provider; layers, relations, scale, ports, health, start order) and `scenario.yaml` (Docker Compose + Victoria). `telemetry/<stack>.yaml`: the services of each telemetry stack, to add to the catalog so they are supervised too. |
| [`scenarios/`](scenarios) | The shop on each platform with each stack: `docker-<stack>.yaml` and `kubernetes-<stack>.yaml`, for `victoria`, `lgtm`, `elk`, `opensearch`, `greptimedb`, `openobserve`, `quickwit`, `signoz`, `netdata`, `zabbix`, `tig`, `sentry` and `glitchtip`. |
| [`plant/`](plant) | Two sites (a plant and a cloud) and what runs in each one (`placement`), and hardware nodes. `scenario-plant.yaml` is the plant's own oversight (on the `fake` platform: try it without containers); `scenario-cloud.yaml` the cloud's (Kubernetes + LGTM), which reads the plant's state through its peer. |

## Try one

```bash
cd packages/oversight
cargo run -q --bin oversight -- config check --config examples/scenarios/kubernetes-lgtm.yaml
cargo run -q --bin oversight -- config check --config examples/scenarios/docker-elk.yaml --show   # merged, each key with its file
cargo run -q --bin oversight -- status --config examples/plant/scenario-plant.yaml                # the fake platform
```

The stacks that need a secret read it from the environment (`SENTRY_TOKEN`, `GLITCHTIP_TOKEN`; `fragments/README.md` has every one):
without it, `config check` says which one is missing.

## Write your own

1. Write your catalog (`services`, `nodes`, `layers`, `sites`, `placement`, `order`: docs/OVERSIGHT.md §5–§6). It can be
   generated from your own sources: it is plain data.
2. Pick a platform and a stack fragment and set their `vars` (`fragments/README.md`).
3. Set `instance` (`name`, `site`, `api`, `stateDir`) and, if it shows other sites, `peers`.
4. `oversight config check --config scenario.yaml` until it says `ok`.
