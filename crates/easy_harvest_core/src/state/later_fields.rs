//! What a later version of the app added to a record, kept through a load and a save.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The fields of a record that this version does not know. Flattened into the record, so that a
/// save by this version does not drop what a later one wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaterFields(BTreeMap<String, Json>);

/// Any JSON value. Core depends on no JSON crate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Json {
    Null,
    Bool(bool),
    Unsigned(u64),
    Signed(i64),
    Float(f64),
    Text(String),
    List(Vec<Self>),
    Record(BTreeMap<String, Self>),
}

/// JSON has no NaN, so each value equals itself.
impl Eq for Json {}
