"""The failed requests of the gateway, as errors of Sentry.

It takes the traces the Collector sends (OTLP, JSON) and, for each span of a request that ended in 4xx or 5xx, or with an error,
sends an event to the project of SENTRY_DSN: GlitchTip groups them in issues by route and status, each with its trace.
"""
import json
import os
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

DSN = urlsplit(os.environ["SENTRY_DSN"])
ENVELOPES = f"{DSN.scheme}://{DSN.hostname}:{DSN.port or 80}/api{DSN.path}/envelope/"
SERVER = (2, "SPAN_KIND_SERVER")
FAILED = (2, "STATUS_CODE_ERROR")


def plain(attributes):
    return {a["key"]: str(next(iter(a["value"].values()), "")) for a in attributes or []}


def events(traces):
    for resource in traces.get("resourceSpans", []):
        of = plain(resource.get("resource", {}).get("attributes"))
        for scope in resource.get("scopeSpans", []):
            for span in scope.get("spans", []):
                attributes = plain(span.get("attributes"))
                status = attributes.get("http.response.status_code", "")
                failed = span.get("status", {}).get("code") in FAILED
                if span.get("kind") in SERVER and (failed or status[:1] in ("4", "5")):
                    yield event(of, span, attributes, status, failed)


def event(of, span, attributes, status, failed):
    kind = f"HTTP {status}" if status else attributes.get("error.type", "Error")
    message = span.get("status", {}).get("message", "")
    return {
        "event_id": uuid.uuid4().hex,
        "timestamp": int(span["endTimeUnixNano"]) / 1e9,
        "platform": "other",
        "level": "error" if failed or status[:1] == "5" else "warning",
        "transaction": span["name"],
        "server_name": of.get("host.name", ""),
        "exception": {"values": [{"type": kind, "value": span["name"] + (f": {message}" if message not in ("", status) else "")}]},
        "fingerprint": [span["name"], kind],
        "contexts": {"trace": {"trace_id": span["traceId"], "span_id": span["spanId"], "op": "http.server"}},
        "tags": {"service": of.get("service.name", ""), "trace_id": span["traceId"], **({"status": status} if status else {})},
        "extra": attributes,
    }


def send(body):
    lines = [{"event_id": body["event_id"]}, {"type": "event"}, body]
    headers = {"Content-Type": "application/x-sentry-envelope", "X-Sentry-Auth": f"Sentry sentry_version=7, sentry_key={DSN.username}"}
    data = "\n".join(json.dumps(line) for line in lines).encode()
    urllib.request.urlopen(urllib.request.Request(ENVELOPES, data, headers), timeout=5).read()


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        traces = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        status = 200
        try:
            for body in events(traces):
                send(body)
        except OSError as e:
            print("not sent:", e)
            # the Collector sends the batch again
            status = 503
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("", 4318), Handler).serve_forever()
