---
title: Restart a service with care
description: Look at who depends on it, restart it and check that it came back
arguments:
  - name: service
    description: The id of the service, or its name
    required: true
  - name: reason
    description: Why (optional)
tools: [service_get, topology_get, service_restart]
---
Restart the service `{{service}}`.{{#reason}} Why: {{reason}}{{/reason}}

1. `service_get`: how it is now, and whether `restart` is in its `capabilities`. If it isn't, say why (`unavailable`) and stop.
2. `topology_get`: who relates to it. If one of them requires it and is running, say who will notice and wait for the person's
   confirmation before going on.
3. `service_restart`, once.
4. `service_get` until it leaves `starting` (every few seconds, for two minutes at most). If you have `service_logs`, read its
   first lines after the restart.
5. The state of who depends on it.

Say how it was, how it is and how long it took. If it didn't come back, don't restart it again: show what its logs say.
