---
title: Diagnose a service
description: Why a service fails or behaves badly - its state, its logs and what it depends on
arguments:
  - name: service
    description: The id of the service, or its name
    required: true
  - name: symptom
    description: What was noticed (optional)
tools: [service_get, service_logs, topology_get]
---
Find out what is happening to the service `{{service}}`.{{#symptom}} What was noticed: {{symptom}}{{/symptom}}

1. `service_get`: state, health, restarts of each instance, dependencies that aren't running.
2. `service_logs` with `tail` 200. If it is much, `contains` with the error you see. Look at the first error, not at the last.
3. If a dependency is failing, do the same with it: it may be the cause.
4. `services_stats` of the service: memory next to its limit, CPU.
5. If you also have the MCP of `oversight-ops`: `metrics_query` to see since when, and `traces_search` with `errors`.

Change nothing. Answer with the cause and the lines or numbers that show it, how sure you are, and what you propose. If a
restart would only hide it, say so. If the evidence isn't enough, say what is missing.
