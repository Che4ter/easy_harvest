//! The domain of `easy_harvest`: the time facade, the Harvest data types, public holidays, the
//! statistics, and the data half of every persisted store. Plain data and pure functions; no
//! runtime, I/O, GUI or OS crate (ADR-0006).

pub mod booked;
pub mod bookings;
pub mod budget_split;
pub mod carryover;
pub mod holidays;
pub mod models;
pub mod pensum;
pub mod search;
pub mod secret;
pub mod show;
pub mod state;
pub mod stats;
pub mod time;
pub mod typed;
pub mod unsubmitted;
