//! Who calls whom, in a trace (docs/OVERSIGHT.md §7.4). A service that sends its spans is known by its `service.name`; one that
//! doesn't (a database, an engine, another's API) is known by where the span that calls it says it goes. Pure: what a trace says,
//! read with the names of the domain. What it doesn't say isn't guessed: who called without sending its span is nobody known.
use std::collections::{BTreeMap, HashMap, HashSet};

use oversight_domain::Catalog;
use serde::Serialize;

use crate::ports::{Span, Trace, TraceSummary};
use crate::telemetry::selector;

/// One end of a call: a service of the domain (`id`), or what the trace calls it. Without a name, nobody known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Party {
    pub id: Option<String>,
    pub name: Option<String>,
}

/// The calls of one to another.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub from: Party,
    pub to: Party,
    pub count: u32,
    pub errors: u32,
    pub total_ms: f64,
    pub max_ms: f64,
}

/// A span, and which service of the domain it is of.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracedSpan {
    #[serde(flatten)]
    pub span: Span,
    pub service_id: Option<String>,
    /// What it calls, if that one has no span of its own in the trace.
    pub to: Option<Party>,
}

/// A whole trace, with who calls whom.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Traced {
    pub trace_id: String,
    pub spans: Vec<TracedSpan>,
    pub calls: Vec<Call>,
}

/// A trace of a search, with who calls whom.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TracedSummary {
    #[serde(flatten)]
    pub summary: TraceSummary,
    pub calls: Vec<Call>,
}

/// The traces some services took part in, newest first.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Traces {
    pub traces: Vec<TracedSummary>,
    /// The calls of all of them, together.
    pub calls: Vec<Call>,
    /// The services whose traces couldn't be read, and why.
    pub errors: BTreeMap<String, String>,
}

/// The attributes that say where a call goes, the surest first (OpenTelemetry's, and the ones it had before).
const ADDRESSES: [&str; 5] = [
    "peer.service",
    "server.address",
    "net.peer.name",
    "messaging.destination.name",
    "db.system.name",
];

/// The names the domain's services go by in a trace. A name of two of them is of neither.
#[derive(Debug, Default)]
pub struct Directory {
    /// By `service.name`.
    services: HashMap<String, Option<String>>,
    /// By what another reaches them with.
    addresses: HashMap<String, Option<String>>,
}

impl Directory {
    pub fn new(catalog: &Catalog) -> Self {
        let mut out = Self::default();
        for s in catalog.services.values() {
            let id = s.id.to_string();
            let sent = selector(s).attributes.remove("service.name");
            if let Some(name) = &sent {
                add(&mut out.services, name, &id);
            }
            let runs = s.runs.iter().map(|r| r.workload.as_str());
            for name in [s.id.name.as_str(), s.workload.as_str()]
                .into_iter()
                .chain(sent.as_deref())
                .chain(runs)
            {
                add(&mut out.addresses, name, &id);
            }
        }
        out
    }

    /// Who sends its telemetry with this `service.name`.
    pub(crate) fn sender(&self, name: &str) -> Option<String> {
        self.services.get(&name.to_lowercase()).cloned().flatten()
    }

    /// Who is called so, by any name it has.
    pub(crate) fn address(&self, name: &str) -> Option<String> {
        self.addresses.get(&name.to_lowercase()).cloned().flatten()
    }

    fn service(&self, name: &str) -> Party {
        Party {
            id: self.sender(name),
            name: Some(name.to_owned()).filter(|n| !n.is_empty()),
        }
        .named()
    }

    /// Where a span that calls says it goes.
    fn called(&self, span: &Span) -> Option<Party> {
        if !calls_out(span) {
            return None;
        }
        let name = ADDRESSES
            .iter()
            .filter_map(|a| span.attributes.get(*a))
            .find(|v| !v.is_empty())?;
        let whole = name.to_lowercase();
        // `orders.shop.svc.cluster.local` is `orders`, if it is called so
        let id = [whole.as_str(), whole.split('.').next().unwrap_or(&whole)]
            .iter()
            .find_map(|n| self.address(n));
        Some(
            Party {
                id,
                name: Some(name.clone()),
            }
            .named(),
        )
    }

    pub fn read(&self, trace: Trace) -> Traced {
        let by_id: HashMap<&str, &Span> = trace
            .spans
            .iter()
            .map(|s| (s.span_id.as_str(), s))
            .collect();
        let parent = |s: &Span| s.parent_id.as_deref().and_then(|p| by_id.get(p)).copied();
        // the calls whose other end sent its span too
        let answered: HashSet<&str> = trace
            .spans
            .iter()
            .filter_map(|s| {
                parent(s)
                    .filter(|p| p.service != s.service)
                    .map(|p| p.span_id.as_str())
            })
            .collect();
        let mut calls = vec![];
        let mut to = vec![];
        for s in &trace.spans {
            let here = self.service(&s.service);
            match parent(s) {
                Some(p) if p.service != s.service => {
                    // as the one that calls sees it: with the way there and back
                    let ms = if calls_out(p) {
                        p.duration_ms
                    } else {
                        s.duration_ms
                    };
                    let failed = s.error || (calls_out(p) && p.error);
                    call(
                        &mut calls,
                        self.service(&p.service),
                        here.clone(),
                        ms,
                        failed,
                    );
                }
                Some(_) => {}
                None if matches!(s.kind.as_str(), "server" | "consumer") => {
                    call(
                        &mut calls,
                        Party::default(),
                        here.clone(),
                        s.duration_ms,
                        s.error,
                    );
                }
                None => {}
            }
            let silent = self
                .called(s)
                .filter(|p| *p != here && !answered.contains(s.span_id.as_str()));
            if let Some(p) = &silent {
                call(&mut calls, here, p.clone(), s.duration_ms, s.error);
            }
            to.push(silent);
        }
        Traced {
            trace_id: trace.trace_id,
            spans: trace
                .spans
                .into_iter()
                .zip(to)
                .map(|(span, to)| TracedSpan {
                    service_id: self.service(&span.service).id,
                    span,
                    to,
                })
                .collect(),
            calls,
        }
    }
}

impl Party {
    /// A service of the domain, by its name there.
    fn named(mut self) -> Self {
        if let Some((_, name)) = self.id.as_deref().and_then(|id| id.split_once('/')) {
            self.name = Some(name.to_owned());
        }
        self
    }
}

impl Traced {
    /// Only what is of the services seen: of the rest, neither their spans nor that they were called.
    #[must_use]
    pub fn only(mut self, sees: impl Fn(&str) -> bool) -> Self {
        let known = |id: &Option<String>| id.as_deref().is_some_and(&sees);
        self.spans.retain(|s| known(&s.service_id));
        for s in &mut self.spans {
            s.to = s.to.take().filter(|p| known(&p.id));
        }
        self.calls.retain(|c| known(&c.from.id) && known(&c.to.id));
        self
    }

    /// Its summary. The root may be of who didn't send its span: then it is the first one there is.
    pub fn summary(self, mut found: TraceSummary) -> TracedSummary {
        if found.root_name.is_empty()
            && let Some(first) = self
                .spans
                .iter()
                .min_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms))
        {
            found.root_name.clone_from(&first.span.name);
            found.root_service.clone_from(&first.span.service);
        }
        TracedSummary {
            summary: found,
            calls: self.calls,
        }
    }
}

impl TracedSummary {
    /// Whether one known calls another in it.
    pub fn between(&self) -> bool {
        self.calls.iter().any(|c| c.from.name.is_some())
    }
}

/// The calls of several traces, together, in the order they are first seen.
pub fn together<'a>(traces: impl Iterator<Item = &'a TracedSummary>) -> Vec<Call> {
    let mut out: Vec<Call> = vec![];
    for c in traces.flat_map(|t| &t.calls) {
        let one = same(&mut out, c.from.clone(), c.to.clone());
        one.count += c.count;
        one.errors += c.errors;
        one.total_ms += c.total_ms;
        one.max_ms = one.max_ms.max(c.max_ms);
    }
    out
}

fn calls_out(s: &Span) -> bool {
    matches!(s.kind.as_str(), "client" | "producer")
}

fn add(names: &mut HashMap<String, Option<String>>, name: &str, id: &str) {
    names
        .entry(name.to_lowercase())
        .and_modify(|had| {
            if had.as_deref() != Some(id) {
                *had = None;
            }
        })
        .or_insert_with(|| Some(id.to_owned()));
}

fn same(calls: &mut Vec<Call>, from: Party, to: Party) -> &mut Call {
    let at = calls
        .iter()
        .position(|c| c.from == from && c.to == to)
        .unwrap_or_else(|| {
            calls.push(Call {
                from,
                to,
                ..Call::default()
            });
            calls.len() - 1
        });
    &mut calls[at]
}

fn call(calls: &mut Vec<Call>, from: Party, to: Party, ms: f64, failed: bool) {
    let one = same(calls, from, to);
    one.count += 1;
    one.errors += u32::from(failed);
    one.total_ms += ms;
    one.max_ms = one.max_ms.max(ms);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> Directory {
        let mut d = Directory::default();
        for name in ["ide", "gateway", "orders"] {
            add(&mut d.services, name, &format!("main/{name}"));
        }
        for name in ["gateway", "orders", "postgres"] {
            add(&mut d.addresses, name, &format!("main/{name}"));
        }
        d
    }

    fn span(id: &str, parent: Option<&str>, service: &str, kind: &str, to: &str) -> Span {
        let attributes = [("server.address".to_owned(), to.to_owned())];
        Span {
            span_id: id.into(),
            parent_id: parent.map(str::to_owned),
            service: service.into(),
            name: id.into(),
            kind: kind.into(),
            duration_ms: 2.0,
            attributes: attributes.into_iter().filter(|a| !a.1.is_empty()).collect(),
            ..Span::default()
        }
    }

    fn told(calls: &[Call]) -> Vec<String> {
        calls
            .iter()
            .map(|c| {
                let name = |p: &Party| p.id.clone().or(p.name.clone()).unwrap_or("?".into());
                format!("{} > {} x{}", name(&c.from), name(&c.to), c.count)
            })
            .collect()
    }

    fn read(spans: Vec<Span>) -> Traced {
        directory().read(Trace {
            trace_id: "a".into(),
            spans,
        })
    }

    #[test]
    fn a_request_goes_through_the_services_to_the_engines_that_send_no_spans() {
        let t = read(vec![
            span("click", None, "ide", "internal", ""),
            span("post", Some("click"), "ide", "client", "gateway"),
            span("execute", Some("post"), "gateway", "server", ""),
            span("q1", Some("execute"), "gateway", "client", "postgres"),
            span(
                "q2",
                Some("execute"),
                "gateway",
                "client",
                "postgres.data.svc.cluster.local",
            ),
            span("q3", Some("execute"), "gateway", "client", "mongo.example"),
        ]);
        assert_eq!(
            told(&t.calls),
            [
                "main/ide > main/gateway x1",
                "main/gateway > main/postgres x2",
                "main/gateway > mongo.example x1"
            ]
        );
        // the gateway answered with its own span: the call isn't told twice
        assert_eq!(t.spans[1].to, None);
        assert_eq!(
            t.spans[3].to.as_ref().unwrap().name.as_deref(),
            Some("postgres")
        );
        assert_eq!(t.spans[2].service_id.as_deref(), Some("main/gateway"));
    }

    #[test]
    fn who_called_without_a_span_is_nobody_known() {
        let t = read(vec![span("get", Some("lost"), "gateway", "server", "")]);
        assert_eq!(told(&t.calls), ["? > main/gateway x1"]);
        let s = t.summary(TraceSummary::default());
        assert_eq!((s.summary.root_name.as_str(), s.between()), ("get", false));
    }

    #[test]
    fn a_name_of_two_services_is_of_neither() {
        let mut d = directory();
        add(&mut d.addresses, "postgres", "other/postgres");
        let q = span("q", None, "gateway", "client", "postgres");
        assert_eq!(d.called(&q).unwrap().id, None);
    }

    #[test]
    fn who_sees_a_part_isnt_told_of_the_rest() {
        let t = read(vec![
            span("click", None, "ide", "internal", ""),
            span("post", Some("click"), "ide", "client", "gateway"),
            span("execute", Some("post"), "gateway", "server", ""),
            span("q1", Some("execute"), "gateway", "client", "postgres"),
        ]);
        let part = t.only(|id| id != "main/postgres" && id != "main/ide");
        assert_eq!(part.spans.len(), 2);
        assert!(part.calls.is_empty());
        assert!(part.spans.iter().all(|s| s.to.is_none()));
    }
}
