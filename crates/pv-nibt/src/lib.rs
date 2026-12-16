//! NIBT 2025 (SN 411000) protections of a PV installation and its single-line diagram.
//!
//! - [`engine`]: which protective devices the installation needs (surge protection, string
//!   fuses, combiner box, DC isolation, breakers and RCDs, EV charger), each with its status,
//!   NIBT reference and reason; checks of the supply, the battery and the earthing.
//! - [`cables`]: AC / DC / PE sections.
//! - [`facts`]: the inverter facts the rules need.
//! - [`gak`]: the combiner boxes Younergy buys and the choice of one.
//! - [`project`]: the engine's inputs read from a project.
//! - [`sld`]: the single-line diagram as drawing primitives (SVG in the app, DXF export).
//!
//! The rules and their acceptance cases come from the Younergy single-line tool
//! (energyswitCH `younergy-sld`), with its author's agreement.

pub mod cables;
pub mod engine;
pub mod facts;
pub mod gak;
mod msg;
pub mod project;
pub mod sld;

pub use engine::{evaluate, Device, DeviceId, Evaluation, Inputs, Status};
pub use msg::Msg;

#[cfg(test)]
mod tests;
