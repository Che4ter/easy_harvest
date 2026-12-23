//! The people of the bookings, and which of them is chosen.

use super::BookingsPageState;
use crate::app::EasyHarvest;
use easy_harvest_core::bookings::{self, Booking};

/// A person Harvest gives no name of.
const UNNAMED: &str = "Unnamed person";

/// Whose bookings are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Whose {
    Everyone,
    #[default]
    You,
    /// Somebody else, by their Harvest id.
    Other(i64),
}

impl Whose {
    /// The user to filter by; `own` is the user of the app.
    pub(super) fn user_id(self, own: Option<i64>) -> Option<i64> {
        match self {
            Self::Everyone => None,
            Self::You => own,
            Self::Other(id) => Some(id),
        }
    }
}

/// One line of the list to choose from.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonChoice {
    pub whose: Whose,
    /// The name; for the user "You" with the name.
    pub label: String,
}

/// Leaves out the name.
impl std::fmt::Debug for PersonChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersonChoice")
            .field("whose", &self.whose)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for PersonChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

impl BookingsPageState {
    /// The name of somebody else with a booking.
    pub fn name_of(&self, user_id: i64) -> &str {
        let whose = Whose::Other(user_id);
        let known = self.people.iter().find(|choice| choice.whose == whose);
        known.map_or(UNNAMED, |choice| &choice.label)
    }

    /// Whether the choice of a person hides something or could: not while all that came is the
    /// user's own. Without any booking it stays, so that it does not go away under the pointer.
    pub fn is_person_choice_shown(&self) -> bool {
        let is_only_own = !self.bookings.is_empty() && self.people.len() == 2;
        !is_only_own
    }

    /// What to say when nothing is listed because of the chosen person; `None` when the others
    /// have nothing either.
    pub fn hidden_text(&self) -> Option<String> {
        let others = self.listing.of_others;
        let who = match self.whose {
            Whose::Everyone => return None,
            Whose::You => "You have",
            Whose::Other(id) => &format!("{} has", self.name_of(id)),
        };
        let nothing = if self.only_without_note || !self.search.trim().is_empty() {
            "no bookings that match the filters"
        } else {
            "no bookings here"
        };
        (self.listing.days.is_empty() && others > 0)
            .then(|| format!("{who} {nothing}, others have {others}."))
    }
}

impl EasyHarvest {
    /// Everyone, the user, and the others by name. People with the same name get a number. The
    /// chosen person is kept without a booking: they may have one in another period.
    pub(super) fn people_in(&self, found: &[Booking]) -> Vec<PersonChoice> {
        let page = &self.bookings;
        let mut names = bookings::people(found);
        if let Some(own) = self.harvest_user_id {
            names.remove(&own);
        }
        if let Whose::Other(id) = page.whose {
            names.entry(id).or_insert_with(|| Some(page.name_of(id)));
        }
        let name = |(id, name): (i64, Option<&str>)| {
            let member = self.team_settings.member(id);
            let member = member.map(|m| &*m.display_name);
            let name = name.or(member.filter(|name| !name.trim().is_empty()));
            let name = name.unwrap_or(UNNAMED);
            (name.to_lowercase(), id, name.to_owned())
        };
        let mut others: Vec<_> = names.into_iter().map(name).collect();
        others.sort_unstable();
        let choice = |whose, label: &str| PersonChoice {
            whose,
            label: label.to_owned(),
        };
        let you = page.own_name.as_ref();
        let you = you.map_or_else(|| "You".to_owned(), |name| format!("You ({name})"));
        let mut choices = vec![
            choice(Whose::Everyone, "Everyone"),
            choice(Whose::You, &you),
        ];
        let mut previous = String::new();
        let mut same = 1;
        for (lower, id, mut label) in others {
            same = if lower == previous { same + 1 } else { 1 };
            previous = lower;
            if same > 1 {
                label = format!("{label} ({same})");
            }
            choices.push(PersonChoice {
                whose: Whose::Other(id),
                label,
            });
        }
        choices
    }
}
