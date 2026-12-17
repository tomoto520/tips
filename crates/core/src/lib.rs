//! Core domain layer for Tips.
//!
//! Deliberately free of GPUI and platform UI dependencies so that storage,
//! migration, i18n and snapping logic can be unit-tested headlessly and reused
//! by every platform shell.

pub mod db;
pub mod i18n;
pub mod snap;
