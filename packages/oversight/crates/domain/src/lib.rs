//! Oversight's model (docs/OVERSIGHT.md, part A): what is
//! supervised and drawn, independent of any environment. Pure: no I/O, no
//! names of any product.
pub mod catalog;
pub mod id;
pub mod state;
pub mod text;
pub mod view;

pub use catalog::{
    About, Catalog, Endpoint, Health, Layer, License, Node, NodeKind, Order, Placement, PortNote,
    Relation, RelationKind, Requires, Run, Scale, Service, Site, VolumeTarget, VolumeUse, place,
};
pub use id::NodeId;
pub use state::{State, aggregate};
pub use text::Text;
pub use view::{Aspect, Aspects, Facts, RoleItem, Selector, View, ViewLayer, ViewRole, chosen};
