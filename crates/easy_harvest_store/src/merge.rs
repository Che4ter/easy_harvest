//! Putting this session's change onto a file another session may have changed meanwhile.
//!
//! A three-way merge on JSON: `seen` is what this session last read or wrote, `mine` is what it
//! wants to save, `theirs` is what the file holds now. Only the difference between `seen` and
//! `mine` is applied to `theirs`; everything else, also a field only a newer version knows,
//! stays as it is there.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// The fields that tell which record a list element is, per kind of record; the first set whose
/// fields the element all has is used. In this order because a layout card has an `id` too.
const IDENTITIES: [&[&str]; 5] = [
    // Team member.
    &["harvest_user_id"],
    // Favorite.
    &["project_id", "task_id", "use_count"],
    // Entry template: it has no id, so an edited one counts as removed and added.
    &["label", "project_id", "task_id", "hours", "notes"],
    // Card of the Projects page.
    &["kind", "id"],
    // Overtime adjustment, project budget.
    &["id"],
];

/// `theirs` with the changes from `seen` to `mine` applied.
pub(crate) fn merge(seen: &Value, mine: &Value, theirs: Value) -> Value {
    if seen == mine {
        return theirs;
    }
    match (seen, mine, theirs) {
        (Value::Object(seen), Value::Object(mine), Value::Object(theirs)) => {
            Value::Object(merge_fields(seen, mine, theirs))
        }
        (Value::Array(seen), Value::Array(mine), Value::Array(theirs)) => {
            Value::Array(merge_items(seen, mine, &theirs))
        }
        (_, mine, _) => mine.clone(),
    }
}

/// What `seen` counts as when it has no value where `mine` has one: an empty value of its kind,
/// so that what both sides added is kept.
fn or_empty(seen: Option<&Value>, mine: &Value) -> Value {
    match (seen, mine) {
        (Some(seen), _) => seen.clone(),
        (None, Value::Object(_)) => Value::Object(Map::new()),
        (None, Value::Array(_)) => Value::Array(Vec::new()),
        (None, _) => Value::Null,
    }
}

fn merge_fields(
    seen: &Map<String, Value>,
    mine: &Map<String, Value>,
    mut theirs: Map<String, Value>,
) -> Map<String, Value> {
    let renumbered = renumber_added(seen, mine, &theirs);
    let mine = renumbered.as_ref().unwrap_or(mine);
    let of_person = seen_of_person(seen, mine, &theirs);
    let seen = of_person.as_ref().unwrap_or(seen);
    let keys: BTreeSet<&String> = seen.keys().chain(mine.keys()).collect();
    for key in keys {
        let (before, after) = (seen.get(key), mine.get(key));
        if before == after || keeps_users_carryover(before, after, theirs.get(key)) {
            continue;
        }
        if key == "typed_vacation" {
            merge_typed_vacation(before, after, &mut theirs);
            continue;
        }
        let Some(after) = after else {
            theirs.shift_remove(key);
            continue;
        };
        let is_only_stale = is_only_made_stale(before, after);
        // In place, so the file keeps the order of its fields.
        let Some(found) = theirs.get_mut(key) else {
            // A result that was deleted there stays deleted.
            if is_only_stale {
                continue;
            }
            theirs.insert(key.clone(), after.clone());
            continue;
        };
        if is_only_stale || (is_result(after) && is_made_stale(before, found)) {
            let result = if is_only_stale {
                found.take()
            } else {
                after.clone()
            };
            *found = with_stale(result);
            continue;
        }
        *found = match key.as_str() {
            "next_id" => found.as_u64().max(after.as_u64()).into(),
            "use_count" => added_uses(before, after, found),
            "recalculate_from" => earliest_mark(before, after, found),
            // One result: the fields belong together. A field only a newer version knows goes too,
            // because it belonged to the replaced result.
            _ if ["is_user_defined", "vacation_days"]
                .iter()
                .any(|field| after.get(field).is_some()) =>
            {
                after.clone()
            }
            _ => merge(&or_empty(before, after), after, found.take()),
        };
    }
    theirs
}

/// Whether `value` is a computed carryover.
fn is_result(value: &Value) -> bool {
    value.get("vacation_days").is_some()
}

/// `result`, to be calculated again.
fn with_stale(mut result: Value) -> Value {
    if let Value::Object(result) = &mut result {
        result.insert("stale".to_owned(), true.into());
    }
    result
}

/// Whether `result` is to be calculated again and was not in `before`.
fn is_made_stale(before: Option<&Value>, result: &Value) -> bool {
    let is_stale = |value: &Value| value.get("stale") == Some(&Value::Bool(true));
    is_stale(result) && !before.is_some_and(is_stale)
}

/// Whether the only change to a result is that it is to be calculated again. What it holds does not
/// matter then: another computer may have calculated or deleted it meanwhile.
fn is_only_made_stale(before: Option<&Value>, after: &Value) -> bool {
    is_made_stale(before, after) && before.cloned().map(with_stale).as_ref() == Some(after)
}

/// Whether the year carryover in the file was typed by the user on another computer and the
/// change here is only an automatic one.
fn keeps_users_carryover(
    before: Option<&Value>,
    after: Option<&Value>,
    theirs: Option<&Value>,
) -> bool {
    let typed = |value: Option<&Value>| {
        value
            .and_then(|v| v.get("is_user_defined"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    typed(theirs) && !typed(before) && !typed(after)
}

/// The typed vacation in the file after this session's change. The field is left out while there is
/// none, so without it nothing is typed there: what another computer deleted does not come back,
/// and what it typed stays when the last one is deleted here.
fn merge_typed_vacation(
    before: Option<&Value>,
    after: Option<&Value>,
    theirs: &mut Map<String, Value>,
) {
    let nothing = Value::Object(Map::new());
    let found = theirs.get("typed_vacation").unwrap_or(&nothing).clone();
    let merged = merge(before.unwrap_or(&nothing), after.unwrap_or(&nothing), found);
    if merged == nothing {
        theirs.shift_remove("typed_vacation");
    } else {
        theirs.insert("typed_vacation".to_owned(), merged);
    }
}

/// The use counter in the file plus the uses this session added.
fn added_uses(before: Option<&Value>, after: &Value, theirs: &Value) -> Value {
    let count = |value: &Value| value.as_u64().unwrap_or(0);
    let added = count(after).saturating_sub(before.map_or(0, count));
    count(theirs)
        .saturating_add(added)
        .min(u64::from(u32::MAX))
        .into()
}

/// What `seen` counts as when both sides are one person's entry in the pensum history; `None`
/// for any other object. Only such an entry has the fields `initial` and `mirrored`.
fn seen_of_person(
    seen: &Map<String, Value>,
    mine: &Map<String, Value>,
    theirs: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let is_person = |entry: &Map<String, Value>| {
        ["initial", "mirrored"]
            .iter()
            .all(|f| entry.contains_key(*f))
    };
    if !is_person(mine) || !is_person(theirs) {
        return None;
    }
    let mut seen = seen.clone();
    if seen.is_empty() {
        // Taken over from the old fields before the file was here. What the file has counts as
        // seen, so it stays.
        for field in ["initial", "mirrored"] {
            seen.insert(field.to_owned(), mine.get(field)?.clone());
        }
        let years = |entry: &Map<String, Value>| entry.get("carryover")?.as_object().cloned();
        if let (Some(mut known), Some(found)) = (years(mine), years(theirs)) {
            known.retain(|year, _| found.contains_key(year));
            seen.insert("carryover".to_owned(), known.into());
        }
    } else if mine.get("recalculate_from").is_some_and(Value::is_i64)
        && ["initial", "changes", "extra_vacation", "typed_vacation"]
            .iter()
            .any(|field| seen.get(*field) != mine.get(*field))
    {
        // The changed pensum or list needs the mark, so it counts as set now: another computer
        // may have cleared it after a calculation without this change.
        seen.shift_remove("recalculate_from");
    }
    forget_marked_results(&mut seen, mine, theirs);
    Some(seen)
}

/// When this save clears the mark in the file, the results it came with count as set now, also
/// those that are as this session saw them: another computer may have written others meanwhile,
/// and without the mark nobody would replace them. A result that is gone there stays gone: it was
/// deleted, and a missing one is calculated.
fn forget_marked_results(
    seen: &mut Map<String, Value>,
    mine: &Map<String, Value>,
    theirs: &Map<String, Value>,
) {
    let mark = |entry: &Map<String, Value>| entry.get("recalculate_from").and_then(Value::as_i64);
    let Some(from) = mark(seen).filter(|_| mark(mine).is_none() && mark(theirs) == mark(seen))
    else {
        return;
    };
    let results = |entry: &Map<String, Value>| entry.get("carryover")?.as_object().cloned();
    let known = seen.get_mut("carryover").and_then(Value::as_object_mut);
    if let (Some(mine), Some(theirs), Some(known)) = (results(mine), results(theirs), known) {
        // The result of a year stands under the next one.
        let is_marked = |year: &str| year.parse::<i64>().is_ok_and(|year| year > from);
        let is_in_both = |year: &str| mine.contains_key(year) && theirs.contains_key(year);
        for (year, result) in known {
            if is_marked(year) && is_in_both(year) {
                // Whether it was to be calculated again is still known.
                let stale = result.get("stale").cloned();
                let known = stale.map(|stale| ("stale".to_owned(), stale));
                *result = Value::Object(known.into_iter().collect());
            }
        }
    }
}

/// The first year to calculate again: the earlier one of both computers. Clearing it here
/// removes only the mark seen here, not another one set there meanwhile.
fn earliest_mark(before: Option<&Value>, after: &Value, theirs: &Value) -> Value {
    match (after.as_i64(), theirs.as_i64()) {
        (Some(mine), Some(theirs)) => mine.min(theirs).into(),
        (None, Some(_)) if before != Some(theirs) => theirs.clone(),
        _ => after.clone(),
    }
}

/// The records of a store with running ids (`next_id` and `years`).
fn records(store: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    store
        .get("years")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::values)
        .filter_map(Value::as_array)
        .flatten()
}

/// Two sessions give their first new record the same id. A record added here whose id the file
/// has meanwhile given to another one gets the next free id, also when that one is deleted again:
/// a third session may still show it and delete it by its id. `None` when nothing collides.
fn renumber_added(
    seen: &Map<String, Value>,
    mine: &Map<String, Value>,
    theirs: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let ids = |store| -> BTreeSet<u64> {
        records(store)
            .filter_map(|record| record.get("id")?.as_u64())
            .collect()
    };
    let next_id = |store: &Map<String, Value>| store.get("next_id").and_then(Value::as_u64);
    let given = next_id(theirs)?;
    let mut next = next_id(mine)?.max(given);
    let (seen, theirs) = (ids(seen), ids(theirs));
    let taken: BTreeSet<u64> = ids(mine)
        .into_iter()
        .filter(|id| (*id < given || theirs.contains(id)) && !seen.contains(id))
        .collect();
    if taken.is_empty() {
        return None;
    }
    let mut mine = mine.clone();
    let years = mine.get_mut("years").and_then(Value::as_object_mut)?;
    for record in years
        .values_mut()
        .filter_map(Value::as_array_mut)
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        if record
            .get("id")
            .and_then(Value::as_u64)
            .is_some_and(|id| taken.contains(&id))
        {
            record.insert("id".to_owned(), next.into());
            next += 1;
        }
    }
    mine.insert("next_id".to_owned(), next.into());
    Some(mine)
}

/// Which record `item` is, as a text to compare.
fn identity(item: &Value) -> String {
    IDENTITIES
        .iter()
        .find_map(|fields| {
            let values: Option<Vec<String>> = fields
                .iter()
                .map(|field| item.get(field).map(Value::to_string))
                .collect();
            // The counter only tells a favorite from a template; it is not part of the identity.
            values.map(|values| {
                let id = values
                    .iter()
                    .zip(*fields)
                    .filter(|(_, f)| **f != "use_count");
                id.map(|(value, _)| value.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            })
        })
        .unwrap_or_else(|| item.to_string())
}

/// The items with their identity and, for equal ones, which of them it is.
fn keyed(items: &[Value]) -> Vec<((String, usize), &Value)> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    items
        .iter()
        .map(|item| {
            let id = identity(item);
            let nth = count.entry(id.clone()).or_default();
            *nth += 1;
            ((id, *nth), item)
        })
        .collect()
}

fn merge_items(seen: &[Value], mine: &[Value], theirs: &[Value]) -> Vec<Value> {
    let (seen, mine, theirs) = (keyed(seen), keyed(mine), keyed(theirs));
    let before: BTreeMap<_, _> = seen.iter().map(|(key, item)| (key, *item)).collect();
    let after: BTreeMap<_, _> = mine.iter().map(|(key, item)| (key, *item)).collect();
    let found: BTreeMap<_, _> = theirs.iter().map(|(key, item)| (key, *item)).collect();

    let result = |key: &(String, usize)| -> Option<Value> {
        match (before.get(key), after.get(key), found.get(key)) {
            // Removed here, or removed there and not changed here.
            (Some(_), None, _) => None,
            (Some(before), Some(after), None) if before == after => None,
            (before, Some(after), Some(found)) => Some(merge(
                &or_empty(before.copied(), after),
                after,
                (*found).clone(),
            )),
            (_, Some(after), None) => Some((*after).clone()),
            (None, None, found) => found.map(|found| (*found).clone()),
        }
    };

    // Unless this session changed the order, the order in the file stays.
    let kept = seen
        .iter()
        .map(|(key, _)| key)
        .filter(|k| after.contains_key(k));
    let old_ones = mine.iter().map(|(key, _)| key).take(kept.clone().count());
    let (first, second) = if kept.eq(old_ones) {
        (&theirs, &mine)
    } else {
        (&mine, &theirs)
    };
    let in_first: BTreeSet<_> = first.iter().map(|(key, _)| key).collect();
    first
        .iter()
        .chain(second.iter().filter(|(key, _)| !in_first.contains(key)))
        .filter_map(|(key, _)| result(key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_changed_fields_are_applied() {
        let seen = json!({"a": 1, "b": 1, "c": 1});
        let mine = json!({"a": 2, "b": 1});
        let theirs = json!({"new_field": true, "a": 1, "c": 1, "b": 5});
        // Compared as text: the order of the fields stays too.
        assert_eq!(
            merge(&seen, &mine, theirs).to_string(),
            r#"{"new_field":true,"a":2,"b":5}"#
        );
    }

    #[test]
    fn both_additions_to_a_set_are_kept_and_a_removal_is_applied() {
        assert_eq!(
            merge(&json!([1, 2]), &json!([2, 3]), json!([1, 2, 4])),
            json!([2, 4, 3])
        );
    }

    fn adjustment(id: u64, reason: &str) -> Value {
        json!({"id": id, "date": "2025-01-10", "hours": 1.0, "reason": reason})
    }

    #[test]
    fn two_new_records_with_the_same_id_are_both_kept_with_their_own_id() {
        let seen = json!({"next_id": 0, "years": {}});
        let mine = json!({"next_id": 1, "years": {"2025": [adjustment(0, "mine")]}});
        let theirs = json!({"next_id": 1, "years": {"2025": [adjustment(0, "theirs")]}});
        assert_eq!(
            merge(&seen, &mine, theirs),
            json!({"next_id": 2, "years": {"2025": [adjustment(0, "theirs"), adjustment(1, "mine")]}})
        );
    }

    /// The file had a record 1 that was deleted. Whoever still shows it would delete the new one.
    #[test]
    fn the_id_of_a_deleted_record_is_not_given_again() {
        let seen = json!({"next_id": 1, "years": {"2025": [adjustment(0, "GLaDOS")]}});
        let mine = json!({"next_id": 2, "years": {
            "2025": [adjustment(0, "GLaDOS"), adjustment(1, "Wheatley")]
        }});
        let theirs = json!({"next_id": 2, "years": {"2025": [adjustment(0, "GLaDOS")]}});
        assert_eq!(
            merge(&seen, &mine, theirs),
            json!({"next_id": 3, "years": {
                "2025": [adjustment(0, "GLaDOS"), adjustment(2, "Wheatley")]
            }})
        );
    }

    #[test]
    fn a_deleted_record_is_deleted_and_the_others_stay() {
        let seen =
            json!({"next_id": 2, "years": {"2025": [adjustment(0, "a"), adjustment(1, "b")]}});
        let mine = json!({"next_id": 2, "years": {"2025": [adjustment(1, "b")]}});
        let theirs = json!({"next_id": 3, "years": {
            "2025": [adjustment(0, "a"), adjustment(1, "b"), adjustment(2, "c")]
        }});
        assert_eq!(
            merge(&seen, &mine, theirs),
            json!({"next_id": 3, "years": {"2025": [adjustment(1, "b"), adjustment(2, "c")]}})
        );
    }

    #[test]
    fn a_record_deleted_there_stays_deleted_unless_it_was_changed_here() {
        let seen = json!([{"id": 1, "name": "a"}, {"id": 2, "name": "b"}]);
        let mine = json!([{"id": 1, "name": "a"}, {"id": 2, "name": "changed"}]);
        assert_eq!(
            merge(&seen, &mine, json!([])),
            json!([{"id": 2, "name": "changed"}])
        );
    }

    #[test]
    fn uses_of_a_favorite_add_up() {
        let favorite = |count: u32, pinned: bool| json!([{"project_id": 1, "task_id": 2, "is_pinned": pinned, "use_count": count}]);
        assert_eq!(
            merge(&favorite(3, false), &favorite(4, false), favorite(8, true)),
            favorite(9, true)
        );
        assert_eq!(
            merge(&json!([]), &favorite(1, false), favorite(8, true))[0]["use_count"],
            9
        );
    }

    fn template(label: &str) -> Value {
        json!({"label": label, "project_id": 1, "task_id": 2, "hours": "", "notes": ""})
    }

    #[test]
    fn a_new_order_is_kept_with_the_others_additions_at_the_end() {
        let (a, b, c) = (template("a"), template("b"), template("c"));
        assert_eq!(
            merge(&json!([a, b]), &json!([b, a]), json!([a, b, c])),
            json!([b, a, c])
        );
        // An item put in front of the others is a new order too.
        assert_eq!(
            merge(&json!([a, b]), &json!([c, a, b]), json!([a, b])),
            json!([c, a, b])
        );
    }

    #[test]
    fn adding_and_removing_leaves_the_order_of_the_file() {
        let (a, b, c) = (template("a"), template("b"), template("c"));
        assert_eq!(
            merge(&json!([a, b]), &json!([b, c]), json!([b, a])),
            json!([b, c])
        );
        // Two equal templates are two templates.
        assert_eq!(
            merge(&json!([a, a]), &json!([a]), json!([a, a, b])),
            json!([a, b])
        );
    }

    #[test]
    fn an_automatic_carryover_never_replaces_a_typed_one_from_another_computer() {
        let entry =
            |hours: f64, typed: bool| json!({"overtime_hours": hours, "is_user_defined": typed});
        let typed = json!({"2025": entry(7.0, true)});
        for (seen, mine) in [
            (json!({}), json!({"2025": entry(1.0, false)})),
            (json!({"2025": entry(1.0, false)}), json!({})),
        ] {
            assert_eq!(merge(&seen, &mine, typed.clone()), typed);
        }
        // The user's own new value wins, whole.
        let mine = json!({"2025": entry(9.0, true)});
        assert_eq!(merge(&json!({}), &mine, typed), mine);
    }

    #[test]
    fn a_nested_store_of_a_member_is_merged_too() {
        let member = |percentage: f64, adjustments: Value| {
            json!([{"harvest_user_id": 7, "work_percentage": percentage,
                    "overtime_adjustments": {"next_id": 1, "years": {"2025": adjustments}}}])
        };
        assert_eq!(
            merge(
                &member(1.0, json!([])),
                &member(0.8, json!([])),
                member(1.0, json!([adjustment(0, "theirs")]))
            ),
            member(0.8, json!([adjustment(0, "theirs")]))
        );
    }

    /// The days are saved by month without a merge today; one would need them to be whole.
    #[test]
    fn a_break_of_a_later_version_is_deleted_and_its_day_keeps_the_other_fields() {
        use easy_harvest_core::state::work_day::WorkDay;
        let theirs = json!({
            "date": "2026-04-07", "start_time": "08:00:00", "end_time": null, "site": "Enrichment Center",
            "breaks": [{"start": "12:00:00", "end": "12:30:00", "place": "Test Chamber 17"}]
        });
        let day: WorkDay = serde_json::from_value(theirs.clone()).unwrap();
        let seen = serde_json::to_value(&day).unwrap();
        let mut changed = day;
        changed.breaks.clear();
        let mine = serde_json::to_value(&changed).unwrap();
        let mut expected = theirs.clone();
        expected["breaks"] = json!([]);
        assert_eq!(merge(&seen, &mine, theirs), expected);
    }
}
