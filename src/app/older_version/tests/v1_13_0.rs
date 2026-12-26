//! v1.13.0 as far as the data folder is concerned: which fields of the three files it reads, needs and
//! writes. It keeps them in memory while it runs and never looks at them again.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// The fields it cannot read a file without.
const NEEDED: [&str; 3] = ["account_id", "default_break_minutes", "holiday_task_ids"];
/// The fields it writes always.
const WRITTEN: [&str; 8] = [
    "total_weekly_hours",
    "work_percentage",
    "total_holiday_days_per_year",
    "carryover",
    "first_work_day",
    "team_lead_mode",
    "admin_hint_dismissed",
    "harvest_web_address",
];
/// The fields it leaves out while they say nothing.
const OPTIONAL: [&str; 2] = ["update_channel", "midnight_split_since"];

const NEEDED_OF_MEMBER: [&str; 3] = [
    "harvest_user_id",
    "display_name",
    "total_holiday_days_per_year",
];
const WRITTEN_OF_MEMBER: [&str; 5] = [
    "work_percentage",
    "holiday_task_ids",
    "first_work_day",
    "carryover",
    "overtime_adjustments",
];

/// What it takes for a field that is missing.
fn default_of(field: &str) -> Value {
    match field {
        "total_weekly_hours" => json!(41.0),
        "work_percentage" => json!(1.0),
        "total_holiday_days_per_year" => json!(25),
        "carryover" => json!({}),
        "holiday_task_ids" => json!([]),
        "overtime_adjustments" => json!({ "next_id": 0, "years": {} }),
        "team_lead_mode" | "admin_hint_dismissed" => json!(false),
        "first_work_day" | "harvest_web_address" => Value::Null,
        _ => panic!("{field}"),
    }
}

/// A file as it keeps it: only the fields it knows.
fn known(file: &Value, needed: &[&str], written: &[&str], optional: &[&str]) -> Value {
    let mut kept = Map::new();
    for &field in needed {
        let value = file.get(field);
        kept.insert(field.into(), value.expect("a needed field").clone());
    }
    for &field in written {
        let value = file.get(field).cloned();
        kept.insert(field.into(), value.unwrap_or_else(|| default_of(field)));
    }
    for &field in optional {
        if let Some(value) = file.get(field) {
            kept.insert(field.into(), value.clone());
        }
    }
    Value::Object(kept)
}

/// A figure as it keeps it. The days of a still older version are read and never written.
fn known_figure(figure: &Value) -> Value {
    let or = |field: &str, usual: Value| figure.get(field).cloned().unwrap_or(usual);
    json!({
        "holiday_hours": or("holiday_hours", json!(0.0)),
        "overtime_hours": or("overtime_hours", json!(0.0)),
        "is_user_defined": or("is_user_defined", json!(false)),
    })
}

/// Corrections as it keeps them.
fn known_adjustments(store: &Value) -> Value {
    let one = |entry: &Value| {
        let fields = ["id", "date", "hours", "reason"];
        let fields = fields.map(|field| (field.to_owned(), entry[field].clone()));
        Value::Object(fields.into_iter().collect())
    };
    let years = store["years"].as_object().unwrap().iter();
    let years = years.map(|(year, list)| {
        let list = list.as_array().unwrap().iter().map(one).collect();
        (year.clone(), Value::Array(list))
    });
    json!({ "next_id": store["next_id"], "years": years.collect::<Map<_, _>>() })
}

/// What is inside of the fields of a person, without what it does not know.
fn without_unknown(mut person: Value) -> Value {
    let years = person["carryover"].as_object().unwrap().iter();
    let years = years.map(|(year, figure)| (year.clone(), known_figure(figure)));
    person["carryover"] = years.collect::<Map<_, _>>().into();
    if let Some(store) = person.get("overtime_adjustments") {
        person["overtime_adjustments"] = known_adjustments(store);
    }
    person
}

/// A figure that its user has typed.
pub(in crate::app) fn typed(holiday_hours: f64, overtime_hours: f64) -> Value {
    json!({
        "holiday_hours": holiday_hours, "overtime_hours": overtime_hours, "is_user_defined": true
    })
}

/// A running v1.13.0 with what it has in memory.
pub(in crate::app) struct OldVersion {
    dir: PathBuf,
    pub(in crate::app) settings: Value,
    /// The members of the team.
    pub(in crate::app) members: Vec<Value>,
    /// The corrections of its user.
    pub(in crate::app) adjustments: Value,
}

impl OldVersion {
    /// It reads the files. The year of the first work day gets a zero when it has nothing.
    pub(in crate::app) fn start(dir: &Path) -> Self {
        let read = |name: &str| -> Option<Value> {
            let text = std::fs::read(dir.join(name)).ok()?;
            Some(serde_json::from_slice(&text).unwrap())
        };
        let file = read("settings.json").unwrap();
        let mut settings = without_unknown(known(&file, &NEEDED, &WRITTEN, &OPTIONAL));
        if let Some(day) = settings["first_work_day"].as_str() {
            let year = day.split('-').next().unwrap().to_owned();
            let years = settings["carryover"].as_object_mut().unwrap();
            years.entry(year).or_insert_with(
                || json!({ "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false }),
            );
        }
        let team = read("team_settings.json").unwrap_or_else(|| json!({ "members": [] }));
        let members = team["members"].as_array().unwrap().iter();
        let members = members
            .map(|member| known(member, &NEEDED_OF_MEMBER, &WRITTEN_OF_MEMBER, &[]))
            .map(without_unknown)
            .collect();
        let adjustments = read("overtime_adjustments.json");
        let adjustments = adjustments.unwrap_or_else(|| default_of("overtime_adjustments"));
        Self {
            dir: dir.to_path_buf(),
            settings,
            members,
            adjustments: known_adjustments(&adjustments),
        }
    }

    pub(in crate::app) fn save_settings(&self) {
        self.save("settings.json", &self.settings);
    }

    pub(in crate::app) fn save_team(&self) {
        self.save("team_settings.json", &json!({ "members": self.members }));
    }

    pub(in crate::app) fn save_adjustments(&self) {
        self.save("overtime_adjustments.json", &self.adjustments);
    }

    fn save(&self, name: &str, file: &Value) {
        let text = serde_json::to_string_pretty(file).unwrap();
        std::fs::write(self.dir.join(name), text).unwrap();
    }
}
