---
title: Investigate the errors of a service
description: Which errors a service has, since when and where they start
arguments:
  - name: service
    description: The id of the service, or its name
    required: true
  - name: since
    description: Seconds back from now
    default: "3600"
tools: [alerts_list, logs_search, traces_search, trace_get, metrics_query]
---
Investigate the errors of `{{service}}` in the last {{since}} seconds.

1. `alerts_list` of the service: what fires and since when.
2. `traces_search` with `errors` and `skipHealth`. Group them by operation; of each group, open one with `trace_get` and find
   the first span that failed: that is where it starts, maybe in another service.
3. `logs_search` with `contains` (error, exception, the message you saw). Join them to the traces by `traceId`.
4. `metrics_presets` and `metrics_query` over a longer range: did it start at a moment, or was it always like that?

If a signal has no source, go on with the others and say so. Answer with each kind of error: how many you saw (and whether
the limit cut them), since when, in which service it starts, an example (`traceId`) and the probable cause, apart from what
is proven.
