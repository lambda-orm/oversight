# oversight IDE

Connects to several oversight daemons — each with the URL its backend reaches, optionally its oversight-ops (logs and
metrics) and, if it asks, a token and a stage — and shows in a tree their services, volumes, sources, observability, networks, hosts and views, and opens each one in a tab, with [`@lambdaorm/oversight-ui`](../ui/README.md). Also as a desktop app: [ide-desktop](../ide-desktop/README.md).

## How it reaches the daemons

The browser talks only to the backend of the IDE (`server/server.mjs`, Node without dependencies): it serves the app
and is its proxy. A request to a daemon carries the daemon's URL in its path, `/ov/{base64url of the URL}/{path}`. The
daemons answer no CORS: they never see the browser.

- The URL of a connection is the one **the backend** reaches (`http://oversight:9480` in a compose), not the browser; so is
  its oversight-ops' (`http://oversight-ops:9481`), and both must be in `OVERSIGHT_IDE_TARGETS`.
- A service opened from its tab (HTTP, SSE, WebSocket, MCP) goes the same way, with the token of the connection, another one or none: its
  origin must be there too (`http://orders:8080`). A WebSocket is only taken from the page of the IDE.
- `OVERSIGHT_IDE_TARGETS`: the origins the proxy may reach, separated by commas, or `*` for any (a local IDE). Without
  it the proxy reaches none (`403` that says so): an open proxy would reach any host of its network.
- It keeps no connection and no credential: they stay in the browser (the token for the tab, or remembered if asked).
  It forwards the credential headers and drops cookies, `Origin` and `Referer`.
- A source (docker, kubernetes or a host) is tried and saved in its tab, by a token with `admin` in every stage; the stores of logs, metrics, traces and alerts are
  tried in theirs, by the oversight-ops of the connection.

## Run it

```bash
docker run -p 127.0.0.1:8099:8080 -e OVERSIGHT_IDE_TARGETS='*' flaviorita/oversight-ide
```

Next to the daemons, in the same network:

```yaml
services:
  oversight:
    image: flaviorita/oversight
    volumes: [ "./scenario.yaml:/etc/oversight/config.yaml:ro" ]
  oversight-ide:
    image: flaviorita/oversight-ide
    environment: { OVERSIGHT_IDE_TARGETS: "http://oversight:9480,http://oversight-ops:9481" }
    ports: [ "127.0.0.1:8099:8080" ]
```

## Development

```bash
corepack pnpm --filter @lambdaorm/oversight-ui run build
npm run build && OVERSIGHT_IDE_TARGETS='*' npm start   # the app and its backend on :8080
npm run dev                                            # vite, with /ov/ to the backend on :8080
npm test                                               # the backend and the proxy URLs (node --test)
```
