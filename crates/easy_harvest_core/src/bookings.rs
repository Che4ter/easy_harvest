//! The bookings of one or more projects as a list to look through: by day, filtered, with the sums
//! of what is left.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::models::TimeEntry;
use crate::search::{Search, SearchText};
use crate::time::Date;

/// A time entry with what the list needs of it.
#[derive(Clone, PartialEq)]
pub struct Booking {
    pub id: i64,
    pub date: Date,
    pub hours: f64,
    /// `None` when there is nothing to read in it.
    pub note: Option<String>,
    pub task: String,
    pub project_id: i64,
    pub project: String,
    pub user_id: i64,
    pub user_name: Option<String>,
    pub is_running: bool,
    /// The note and the task.
    text: SearchText,
}

/// Leaves out the person and what they wrote: it may be somebody else's.
impl std::fmt::Debug for Booking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Booking")
            .field("id", &self.id)
            .field("date", &self.date)
            .field("hours", &self.hours)
            .field("project_id", &self.project_id)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

impl Booking {
    /// `None` when the entry has no readable date.
    #[must_use]
    pub fn new(entry: TimeEntry) -> Option<Self> {
        let date = Date::parse_iso(&entry.spent_date)?;
        let note = entry.notes.filter(|note| !note.trim().is_empty());
        let text = note.iter().chain([&entry.task.name]);
        Some(Self {
            id: entry.id,
            date,
            hours: entry.hours,
            text: SearchText::new(text.map(String::as_str)),
            note,
            task: entry.task.name,
            project_id: entry.project.id,
            project: entry.project.name,
            user_id: entry.user.id,
            user_name: entry.user.name,
            is_running: entry.is_running,
        })
    }
}

/// Which of the bookings are listed.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Only those of this user.
    pub user_id: Option<i64>,
    /// Looked for in the note and the task.
    pub search: Search,
    pub only_without_note: bool,
}

/// The listed bookings of one day.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: Date,
    pub hours: f64,
    /// Their places in the list the days were made from.
    pub places: Vec<usize>,
}

/// The listed bookings by day, and their sums.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub days: Vec<Day>,
    pub hours: f64,
    pub bookings: usize,
    pub people: usize,
    /// The bookings of others that the text and the note leave: what only the choice of a user
    /// hides.
    pub of_others: usize,
}

/// Each booking once: the newest day first, and in a day by person, as they follow each other in
/// `people`, and by project.
#[must_use]
pub fn sorted(mut bookings: Vec<Booking>, people: &[i64]) -> Vec<Booking> {
    let mut known = BTreeSet::new();
    bookings.retain(|booking| known.insert(booking.id));
    bookings.sort_by_cached_key(|booking| {
        (
            Reverse(booking.date),
            people.iter().position(|id| *id == booking.user_id),
            booking.project.to_lowercase(),
            booking.id,
        )
    });
    bookings
}

/// What `filter` leaves of `bookings`, which are [`sorted`].
#[must_use]
pub fn list(bookings: &[Booking], filter: &Filter) -> Listing {
    let is_left = |booking: &Booking| {
        !(filter.only_without_note && booking.note.is_some())
            && filter.search.matches(&booking.text)
    };
    let mut listing = Listing::default();
    let mut people = BTreeSet::new();
    for (place, booking) in bookings.iter().enumerate().filter(|(_, b)| is_left(b)) {
        if filter.user_id.is_some_and(|id| id != booking.user_id) {
            listing.of_others += 1;
            continue;
        }
        people.insert(booking.user_id);
        listing.bookings += 1;
        listing.hours += booking.hours;
        match listing.days.last_mut() {
            Some(day) if day.date == booking.date => {
                day.hours += booking.hours;
                day.places.push(place);
            }
            _ => listing.days.push(Day {
                date: booking.date,
                hours: booking.hours,
                places: vec![place],
            }),
        }
    }
    listing.people = people.len();
    listing
}

/// The user of each booking once, with the name if any of them has one.
#[must_use]
pub fn people(bookings: &[Booking]) -> BTreeMap<i64, Option<&str>> {
    let mut people = BTreeMap::new();
    for booking in bookings {
        let name = booking.user_name.as_deref();
        let known = people.entry(booking.user_id).or_insert(None);
        *known = known.or(name.filter(|name| !name.trim().is_empty()));
    }
    people
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ClientRef, ProjectRef, TaskRef, UserRef};

    const CHELL: (i64, &str) = (11, "Chell");
    const GLADOS: (i64, &str) = (15, "GLaDOS");

    fn booking(id: i64, day: u32, who: (i64, &str), hours: f64, note: Option<&str>) -> Booking {
        entry(id, &format!("2026-06-{day:02}"), who, hours, note).unwrap()
    }

    fn entry(
        id: i64,
        date: &str,
        who: (i64, &str),
        hours: f64,
        note: Option<&str>,
    ) -> Option<Booking> {
        Booking::new(TimeEntry {
            id,
            spent_date: date.into(),
            hours,
            hours_without_timer: None,
            rounded_hours: None,
            notes: note.map(str::to_owned),
            is_locked: false,
            is_running: false,
            is_billed: false,
            approval_status: None,
            billable: false,
            timer_started_at: None,
            project: ProjectRef {
                id: 17,
                name: "Test Chamber 17".into(),
                code: None,
            },
            task: TaskRef {
                id: 1,
                name: "Turret QA".into(),
            },
            client: ClientRef {
                id: 1,
                name: "Aperture Science".into(),
            },
            user: UserRef {
                id: who.0,
                name: Some(who.1.into()).filter(|name: &String| !name.is_empty()),
            },
            created_at: String::new(),
            updated_at: String::new(),
        })
    }

    fn ids(bookings: &[Booking], listing: &Listing) -> Vec<Vec<i64>> {
        let day = |day: &Day| day.places.iter().map(|&place| bookings[place].id).collect();
        listing.days.iter().map(day).collect()
    }

    /// The sixth note is only spaces.
    fn week() -> Vec<Booking> {
        let bookings = vec![
            booking(1, 15, CHELL, 2.0, Some("Are you still there?")),
            booking(2, 17, GLADOS, 1.5, None),
            booking(3, 17, CHELL, 0.25, Some("Crème for the cake")),
            booking(4, 16, GLADOS, 4.0, Some("Cake")),
            booking(5, 17, CHELL, 3.0, Some("")),
            booking(6, 15, CHELL, 1.0, Some(" \n ")),
        ];
        sorted(bookings, &[GLADOS.0, CHELL.0])
    }

    #[test]
    fn the_newest_day_is_first_and_a_day_goes_by_person() {
        let bookings = week();
        let listing = list(&bookings, &Filter::default());
        assert_eq!(
            ids(&bookings, &listing),
            [vec![2, 3, 5], vec![4], vec![1, 6]]
        );
        let days: Vec<_> = listing
            .days
            .iter()
            .map(|d| (d.date.day(), d.hours))
            .collect();
        assert_eq!(days, [(17, 4.75), (16, 4.0), (15, 3.0)]);
        assert_eq!(
            (listing.hours, listing.bookings, listing.people),
            (11.75, 6, 2)
        );
    }

    /// A booking that was moved meanwhile comes with two projects, or on two pages of one.
    #[test]
    fn a_booking_that_came_twice_counts_once() {
        let twice = vec![
            booking(1, 15, CHELL, 2.0, None),
            booking(1, 16, CHELL, 2.0, None),
        ];
        assert_eq!(sorted(twice, &[]).len(), 1);
    }

    #[test]
    fn the_sums_are_those_of_what_is_left() {
        let bookings = week();
        let chell = Filter {
            user_id: Some(CHELL.0),
            ..Filter::default()
        };
        let search = |text: &str| Filter {
            search: Search::new(text),
            ..Filter::default()
        };
        let without_note = Filter {
            only_without_note: true,
            ..Filter::default()
        };
        let both = Filter {
            only_without_note: true,
            ..chell.clone()
        };
        for (filter, wanted, sums) in [
            (chell, vec![vec![3, 5], vec![1, 6]], (6.25, 4, 1)),
            (search("CAKE"), vec![vec![3], vec![4]], (4.25, 2, 2)),
            (search("cake creme"), vec![vec![3]], (0.25, 1, 1)),
            // The task is searched too, the person and the project are not.
            (search("turret still"), vec![vec![1]], (2.0, 1, 1)),
            (search("chamber"), vec![], (0.0, 0, 0)),
            (without_note, vec![vec![2, 5], vec![6]], (5.5, 3, 2)),
            (both, vec![vec![5], vec![6]], (4.0, 2, 1)),
        ] {
            let listing = list(&bookings, &filter);
            assert_eq!(ids(&bookings, &listing), wanted, "{filter:?}");
            let found = (listing.hours, listing.bookings, listing.people);
            assert_eq!(found, sums, "{filter:?}");
        }
    }

    #[test]
    fn what_only_the_choice_of_a_user_hides_is_counted() {
        let bookings = week();
        let nobody = Filter {
            user_id: Some(1),
            ..Filter::default()
        };
        let cake = Filter {
            user_id: Some(CHELL.0),
            search: Search::new("cake"),
            ..Filter::default()
        };
        let without_note = Filter {
            user_id: Some(CHELL.0),
            only_without_note: true,
            ..Filter::default()
        };
        for (filter, count) in [
            (Filter::default(), 0),
            (nobody, 6),
            (cake, 1),
            (without_note, 1),
        ] {
            assert_eq!(list(&bookings, &filter).of_others, count, "{filter:?}");
        }
    }

    #[test]
    fn a_person_keeps_the_name_that_any_booking_has() {
        let bookings = [
            booking(1, 15, (12, ""), 1.0, None),
            booking(2, 15, (12, "  "), 1.0, None),
            booking(3, 15, (12, "Wheatley"), 1.0, None),
            booking(4, 15, (13, " "), 1.0, None),
        ];
        let found: Vec<_> = people(&bookings).into_iter().collect();
        assert_eq!(found, [(12, Some("Wheatley")), (13, None)]);
    }

    #[test]
    fn a_booking_needs_a_date() {
        assert_eq!(entry(1, "soon", CHELL, 1.0, None), None);
    }
}
