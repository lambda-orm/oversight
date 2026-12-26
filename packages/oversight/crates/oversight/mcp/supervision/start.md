---
title: Start working with oversight
description: What oversight is, its states and its tools, with the services of this site and, if given, the task
arguments:
  - name: task
    description: What has to be done (optional)
tools: [oversight_guide]
---
{{>guide}}

---

{{services}}

{{#task}}
Your task: {{task}}

Look before acting, change only what the task asks for, and say what you did and what you saw afterwards. Answer in the
language of the task.
{{/task}}
{{^task}}
Call `oversight_whoami` and `services_status`, and say in a few lines how the site is and what you can do here.
{{/task}}
