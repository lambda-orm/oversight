---
title: Compare the use of the services
description: Who uses more, who is growing and who is close to its limit
arguments:
  - name: compared
    description: The services, separated by commas (all of them if none is given)
  - name: range
    description: Seconds back from now
    default: "86400"
tools: [metrics_presets, metrics_compare]
---
Compare the use of {{#compared}}these services: {{compared}}{{/compared}}{{^compared}}all the services{{/compared}} in the last {{range}} seconds.

{{services}}

1. `metrics_presets` of one of them, for the names of the metrics.
2. `metrics_compare` for the CPU, the memory and, if there are, the requests and their errors.
3. Compare `last` with `first` for who grows, and `max` with `avg` for who has peaks. For one that stands out, `metrics_query`
   with `points`.

Answer with a table ordered by use, then what stands out and why it matters. Name the services in `errors`: they are left
out of the comparison, they don't use zero.
