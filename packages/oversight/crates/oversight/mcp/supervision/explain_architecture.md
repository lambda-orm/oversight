---
title: Explain the architecture
description: What there is on this site and how it is related, for someone who has just arrived
arguments:
  - name: focus
    description: A service, a layer or a question to centre it on (optional)
tools: [topology_get, services_status]
---
Explain how this site is built, for someone who has just arrived.{{#focus}} Centre it on: {{focus}}{{/focus}}

Use `topology_get` (layers, nodes, relations) and `services_status` (descriptions with `complete`). Tell what is declared: if
the scenario doesn't say what something is for, say that it doesn't, don't invent it.

1. What the system does, in two or three sentences.
2. The layers, in order, and what is in each one.
3. The path of a request, following the relations.
4. What the rest depends on most: what would stop everything if it failed.

Add a Mermaid diagram with the main nodes and relations, no more than twenty.
