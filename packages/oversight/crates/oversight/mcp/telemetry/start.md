---
title: Start reading the telemetry
description: Which signal answers which question, with the services of this site and, if given, the question
arguments:
  - name: question
    description: What has to be found out (optional)
tools: [telemetry_sources]
---
{{>guide}}

---

{{services}}

{{#question}}
Find out: {{question}}

Answer with the numbers or the lines that show it, and in the language of the question.
{{/question}}
{{^question}}
Call `telemetry_sources` and say in a few lines what can be found out here.
{{/question}}
