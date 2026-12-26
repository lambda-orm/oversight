---
title: Where the time goes
description: The slow requests of a service and which part takes the time
arguments:
  - name: service
    description: The id of the service, or its name
    required: true
  - name: minDurationMs
    description: From how many ms a request is slow
    default: "500"
  - name: since
    description: Seconds back from now
    default: "3600"
tools: [traces_search, trace_get]
---
Find out why the requests of `{{service}}` are slow: the ones of {{minDurationMs}} ms or more in the last {{since}} seconds.

1. `traces_search` with `minDurationMs` and `skipHealth`. If there is none, lower it and say what the longest one takes.
2. Of the two or three longest and one typical, `trace_get`. The time of a span that its children don't cover is its own:
   find the ones with the most.
3. Tell apart one slow step, many small ones in a row (the same query repeated) and a wait between spans.
4. If there are metrics, `metrics_query` in the same period: was the service, or its database, short of CPU?

Answer with the operations, how long they take, the part that takes the time with its percentage, an example (`traceId`) and
what you would change first.
