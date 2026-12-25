# Changelog

### 0.5.0 (2026-12-25)

- `<ov-services>`: the tab Resources is Current (`tab="current"`; `resources` still opens it), and there is a new one, History.
- `<ov-history>`: a chart per metric instead of one at a time, with the range, the services and the metrics to choose
  above (all of them at first). Each service has its colour, the same in the list and in every chart; without `services`,
  it takes the supervised ones from `api`. `<ov-resources>` doesn't include it any more, and
  its table no longer runs over the detail of a service. A first reading without CPU is repeated in a second.
- `<ov-chart>`: a metric of several services in the form that suits it: stacked areas (CPU, memory), stacked columns
  (requests, errors), lines (latency, I/O) or a band per service (up or down); every value at a time with the pointer or
  the arrow keys, and a table. Theme: `--ov-service-1` … `--ov-service-12`.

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
