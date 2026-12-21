# Changelog

### 0.2.0 (2026-12-21)

- `<ov-node>`: a service's detail with its instances, dependencies, ports and logs (tail, follow), and its controls
  (offered by its capabilities, a disabled one says why, each confirmed).
- `<ov-services>`: the list and the detail side by side, for a portal; `<ov-status>` marks the selected service.
- `createClient`: `service`, `logs`, `act`, `whoami`; ids percent-encoded. Published on npm (`publishConfig.access public`).

### 0.1.0 (2026-12-21)

First version: `<ov-status>` (the services of one oversight by layer, their state, replicas and missing
dependencies; search; English and Spanish; themable), `createClient` and the API's types.
