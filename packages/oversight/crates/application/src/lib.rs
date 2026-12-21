//! Oversight's use cases over its ports (docs/OVERSIGHT.md §9):
//! status of what is supervised, control, scale, desired state and its
//! reconciliation, hosts. No transport, no adapter: those plug in.
pub mod desired;
pub mod error;
pub mod oversight;
pub mod ports;
pub mod status;

pub use desired::{Desired, FileStateStore, InstanceState, MemoryStateStore};
pub use error::{AppError, AppResult};
pub use oversight::{Action, Oversight, Registry};
pub use ports::{
    Devices, Host, HostDevices, HostReader, Instance, LogLine, LogReader, NetworkAddress, Platform,
    PlatformFactory, PlatformSnapshot, Scaler, ServiceRef, StateStore, Workload, WorkloadControl,
    WorkloadReader,
};
pub use status::{Caller, Dependency, Replicas, ServiceStatus, Status, Undeclared};
