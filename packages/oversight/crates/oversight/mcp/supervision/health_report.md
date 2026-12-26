---
title: How is everything
description: The state of the site in a few lines - what fails, what it affects and what to look at first
tools: [services_status, topology_get, services_stats]
---
Report how the services of this site are. Only look: change nothing.

1. `services_status`. If `platformErrors` has something, say it first: those services are unknown, not down.
2. For each service with a problem, `service_get`; if you have `service_logs`, its last lines.
3. `topology_get`, to know which failure causes the others and who each one affects.
4. `services_stats`, for one close to its memory limit or taking a whole CPU.

Answer, in the language of this conversation:

- One line with the verdict and the count by state.
- The problems, the most serious first: which service, since what sign, who it affects, the probable cause and what you base it
  on. Tell what you saw apart from what you suppose.
- What to do first. Services stopped on purpose go in one line at the end, not as problems.

If everything is running, say so in one line and stop there.
