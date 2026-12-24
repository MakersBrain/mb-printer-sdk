// SPDX-License-Identifier: AGPL-3.0-or-later
//! Runtime-independent printer capability, discovery, page (head fitting and
//! planning from pages), and printer protocol planning primitives.
//!
//! This crate performs deterministic computation only: platform I/O belongs in
//! `mb-printer-native` or a host adapter, while action execution belongs in
//! `mb-printer-executor`.
#![forbid(unsafe_code)]

pub mod administration;
pub mod capabilities;
pub mod discovery;
pub mod ipp;
pub mod limits;
pub mod media;
pub mod page;
pub mod probe;
pub mod protocol;
pub mod providers;
pub mod raster;
pub mod snmp;
