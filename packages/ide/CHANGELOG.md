# Changelog

### 0.4.0 (2026-12-26)

- oversight-ui 0.6.0.
- The views of the scenario: one is picked at the right of the tabs, and what is seen is of it.
- Desktop: macOS is built apart from Linux and Windows, and tells of a new version only when its files are out.

### 0.3.0 (2026-12-25)

- oversight-ui 0.5.0.
- The tab Resources is Current, and the new tab History shows a chart per metric, with the services and the metrics to
  choose above.
- A bar over everything, as in the Data Gateway's IDE: the tools of the diagram, refresh and search; it hides the
  connections too.
- A service's detail is a narrow panel that can be sized, with six tabs: Summary, Metrics, Logs, Traces, Relations, Details.
- The diagram's groups are arranged on a grid of 12 columns, horizontal or vertical.

### 0.2.0

- Each connection shows `<ov-services>` (oversight-ui 0.3.0): services, resources and hosts; a service's detail with its
  actions, resources, ports and dependencies.
- A connection may name its oversight-ops (optional): the detail then shows the service's logs and metrics.
- `THIRD_PARTY_NOTICES.txt`: the licences of what the bundle includes (JointJS, Lit), in the image and the desktop app.

### 0.1.0 (2026-12-21)

First version: connections to oversight daemons kept in the browser, the status of each one with `<ov-status>` and the
detail of a service; English and Spanish, light and dark; the web image and the desktop app (Linux, Windows, macOS).
