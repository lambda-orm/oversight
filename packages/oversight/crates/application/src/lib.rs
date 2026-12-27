//! Oversight's use cases over its ports (docs/OVERSIGHT.md §9):
//! status of what is supervised, control, scale, desired state and its
//! reconciliation, hosts. No transport, no adapter: those plug in.
pub mod alerts;
pub mod desired;
mod editing;
pub mod error;
mod known;
pub mod layouts;
mod links;
pub mod oversight;
pub mod ports;
pub mod sources;
pub mod status;
pub mod telemetry;
pub mod traces;
pub mod views;

pub use alerts::{Alert, Alerts, Level};
pub use desired::{Desired, FileStateStore, InstanceState, MemoryStateStore};
pub use editing::{Change, Definitions, asked_value, converted};
pub use error::{AppError, AppResult};
pub use known::{Known, KnownCategory, KnownFilter, KnownPage, KnownService, KnownServices};
pub use layouts::{FileLayoutStore, LayoutStore, Layouts, MAX_LAYOUT_BYTES, MemoryLayoutStore};
pub use links::{Link, Signal, Store};
pub use oversight::{
    Action, AllStats, Oversight, Registry, Topology, TopologyLayer, TopologyNode, TopologyRelation,
};
pub use ports::{
    AlertSource, Devices, Fired, HEALTH, Host, HostDevices, HostReader, Instance, InstanceStats,
    LinkQuery, LogLine, LogQuery, LogReader, LogSource, MetricModel, MetricQuery, MetricSource,
    NetworkAddress, Platform, PlatformFactory, PlatformSnapshot, Reached, Scaler, Selector, Series,
    ServiceRef, Span, StateStore, StatsReader, TelemetryFactory, TelemetryLog, Trace, TraceQuery,
    TraceSource, TraceSummary, UiLinks, Workload, WorkloadControl, WorkloadReader, duration,
};
pub use sources::{
    PlatformProbe, SourceAdmin, SourceFiles, Sources, StageSources, Supervision, Variables,
};
pub use status::{
    Caller, Dependency, Replicas, Seen, ServiceStatus, SourceStatus, Status, Undeclared,
};
pub use telemetry::{Compared, Telemetry, TelemetryRegistry, TraceFilter};
pub use traces::{Call, Directory, Party, Traced, TracedSpan, TracedSummary, Traces};
pub use views::{DEFAULT, Look, ViewInfo, ViewLayoutStore, Views};
