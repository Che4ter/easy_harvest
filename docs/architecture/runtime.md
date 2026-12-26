> **Status (2026-12-23):** current — runtime view of startup, booking time and self-update in easy_harvest (arc42 chapter 6).

# Runtime view

The app follows iced's model: `EasyHarvest::update(Message)` changes state and
returns a `Task`; async work (HTTP, file reads) runs inside `Task::perform` and
comes back as a `Message`; `view` renders state. Named exceptions run
synchronously in `update`: the midnight split and its later check
(`recheck_split`), the read and save of the month a work-day transition or edit
changes (`app::work_day_save`), the read and save of a changed store
(`store::Tracked`), and `sync_tray_phase`.

A month file that this session has read or written and that is missing later was probably taken away
by a sync tool, and may come back with days of another computer. So a change is not saved at first, and
the banner says so. When the file is still missing a minute later, the next change writes the shown
month whole again. Another month is never written, because only the changed day is known; opening a day
of it tells that the file is missing and starts the same minute. Every read of a month notes its file for this (`read_work_month`,
and `Touched` of the split); another data folder with data of its own starts without any. While
a month file that can hold an open day or would get one is unreadable, or noted and missing, the split
waits and tries again with every clock read; a damaged file does not hold it up.

The other files of the data folder follow the same rule, in the one save they share (`file_mark.rs` of
the store): a file that this session has read or written and that is missing is not written anew before
a minute is over (`MISSING_WAIT`), counted from the first save that was refused, which the banner tells.
A file that never was there is written at once.

A data file can be a link, for example into a folder under version control. A save replaces the file it
leads to, with the rights that file has, and the link stays. One that leads nowhere is not written.

A file of the data folder is damaged only when it is no whole JSON: then it is backed up and replaced.
One that is whole and holds something this version does not know comes from a later version on another
computer. It counts as unreadable (`StoreError::NotUnderstood`): it is neither backed up nor written,
its data is not shown, and the banner advises to update the app.

## Startup

1. `main` claims to be the only running copy (`instance::claim`): a second one
   shows a message and ends. Then it calls `app::run()`, which starts
   `iced::daemon`. If the lock file cannot be used, the app starts without that
   guard and hands the reason to `EasyHarvest::new`, which starts the log first
   and then notes it there; the icon is installed after that too. If the log
   itself cannot be started, the data folder section of the settings and the
   first page of the setup say so.
2. `EasyHarvest::new` loads bootstrap config, settings, the current month's work
   days, favorites, templates and the other stores from the data directory. It opens the window,
   which says "Starting…" until the API token is read from the OS keyring off its thread
   (next section): the system may ask for a password first. A token in the plaintext file `harvest_token` of an
   older version is moved there, unless there is one already, and the file is deleted; a banner
   then advises to replace the token, until the user closes it. When `midnight_split_since` is
   unset it records today's date there, saving `settings.json` only when the
   file was read. When `settings.json` could not be read, no settings save
   writes it for the rest of the session. Before the first frame it runs
   the midnight split synchronously, so a work day left running over one or
   more midnights is shown ended at 24:00 with its continuation on each later
   day; the banner names that day, because another computer may have ended it
   and the sync may still be on its way. Every file that is damaged or cannot be
   read is named in the banner too, and so is a chosen data folder that is not
   there. Then the pensum history gets an entry for everyone who has none, made
   from the fields of older versions, but only from settings and team files that
   were read. What older versions read is updated from it, and a file is
   written only when something changed. Where an older version changed the first
   work day or the full-time week, the carryovers are calculated
   again and until then not copied over its values. When the history is damaged, cannot be
   read or is missing although `pensum_history_since` is set, no balance and no
   vacation is calculated and nothing writes its file until it can be read, which each look at
   the folder tries again, or the user chooses "Start a new history" in the settings or on the
   page with the usual values. For a missing file the banner says that the folder is probably still syncing, and
   "Start a new history" asks first.
3. With a token and an account id it builds a `HarvestClient` and opens the day
   page; otherwise it opens settings. It starts the background tasks (fetching the user, entries, project assignments and the
   update check). Once the user is known, the carryover jobs start
   ([Carryover jobs](#carryover-jobs)).

The zone of the system is read with every message. When it is set but cannot be read, the app counts
in UTC, which can put work times and the change of day off by hours: a notice says so as long as it
is the case, and the log has a line each time it begins. Linux with neither `TZ` nor
`/etc/localtime` runs in UTC, so nothing is wrong there (`system_zone` in `src/app/clock.rs`).

Time-entry requests always name a user: Harvest answers one without a user id with everybody's
entries. Two guards see to it: `for_user` (`src/app/account/requests.rs`) for what a page reads,
`own_requests` (`src/app/tasks.rs`) for the rest. While the profile is not known, a page load asks
for it first, and its arrival loads the open page. A profile that did not load, as after a start
without a network, is asked for again once a minute and when the tray icon is clicked
(`retry_profile` in `src/app/account.rs`). With a known user the clock asks for the shown day in the
same way when its load failed (`retry_day` in `src/app/entries.rs`).

What a page reads from Harvest has a kind (`AccountRequest`), and one request of each kind runs at a
time (`src/app/account/requests.rs`):

- `for_account` and `for_user` start it and stop the earlier one of its kind. Each request has a
  number that is never used again.
- The answer comes as `Message::Answer` with the kind and the number. `on_answer` is the one place
  that ends the request, also after a failure, and that drops the answer of an earlier one.
- Nobody sets "Loading…". A page says it while the request for its own content, or for the profile,
  runs and was started as `Wait::Shown` (`is_loading`). What the clock asks for is `Wait::Quiet`.
  A quiet request in the place of a shown one is shown too: the page still waits.

A change in Harvest is no such request: a newer one does not stop it (`answer_for_account`, and
"Quitting while Harvest is being changed" below). Its answer asks again for the day and for the
vacation if they are being read at that moment, because what is on its way can be from before the
change (`on_answer_to_change` in `src/app/account.rs`).

What the clock tries again would bring back a line of the red banner that the user has closed. So
closed lines are kept until the user does something new, and for these causes the banner leaves
them out until it has worked once or another cause comes (`note_repeated` and `by_clock` in
`src/app/banner.rs`).

## Work off the thread of the window

The credential store may ask the user for a password, and a change of the data folder copies all files.
Each runs on a thread of its own (`EasyHarvest::off_thread` in `src/app/off_thread.rs`), one at a time,
and what follows is done with the result in the next message, `WorkDone`. The window is drawn all the
time, but it takes no input and says at its bottom what it waits for. Every other message, such as an
answer of Harvest or the tray menu, is kept and handled afterwards in its order. So nothing is changed
or saved during the work, also not into a folder that is being copied.

Quitting waits for the work, and the window says so. Quitting again ends the app at once while the
credential store is asked, which may never answer. A copy is not cut off. When the system ends the app
in the middle of one, only temporary files are left: they get their names when all are there, because
half a folder would be taken for a whole one later. A limit for quitting that runs out meanwhile
counts as soon as work follows that can be cut off. Work that fails ends the wish to quit, so that the user sees why. The work
is on no thread of the blocking pool, because the runtime waits for the end of those. While the app starts, quitting ends it at once. An update is not installed during
the work. Unit tests run such work at the end of `update`, unless `is_real` is set.

## Carryover jobs

`start_carryover_job` (`src/app/carryover.rs`) is the one way a carryover is calculated: at
start, on each new day while the app runs, after an own booking of a past year was made, changed or
deleted, after a change of the data folder, after a change
of the pensum, the first work day, the full-time week or the vacation tasks, after a carryover was
typed or deleted, after an adjustment or an extra vacation day of a past year was added or deleted,
after vacation bookings were corrected, when a result is outdated or a year is missing, and
for "Recalculate All". One job per person reads all years it needs in one task, in order, each
continuing from the one before; `years_to_compute` says which. Members are calculated only in team lead mode, and all of them when
it is switched on. They are calculated one after the other, so the 100 requests Harvest allows in
15 seconds last; a 429 is waited for by the client.

1. Nothing remembers that a past year changed. `outdated_from` (`src/app/pensum/due.rs`) compares
   the note in each result (below) with what applies now and says the first year that differs. That
   one and all after it are due.
2. The job takes over the settings and, for the user, the adjustments, for a member the team. So it
   also counts what another computer changed.
3. The answer replaces all its years with their notes. An answer
   counts only for the job that runs now: a newer job, log out, another data folder and removing
   the member stop the requests and drop the answer. After an error nothing is stored, the
   years stay due and the banner says so. An answer that cannot be saved counts as an error too. The next
   start and the next day try again. The jobs of a new day that failed also get a second try after
   five minutes, because the computer may have just woken up without a network. The banner has one line for the user and one for the whole team. A new cause
   replaces the user's line, and a success removes only these lines.
4. After the save the files are read again. When a result is outdated by then, the job runs once
   more, not a third time.

A new day starts the jobs of everybody as a start does, so what was booked late for last year counts
although the app stays in the tray for weeks. For an older year only the app's own bookings are
known: `follow_own_booking` (`src/app/late_booking.rs`) makes the results after their year stale and starts the user's job.
A carryover taken over from an older version stays in both cases. After an own booking before it
the banner says that it does not count and that "Recalculate All" counts it. Without a start day
nothing calculates the first known carryover; then the line asks for the right figure. The line goes
as soon as that carryover was calculated in any way or another start day is saved. A deletion that
Harvest refuses gives no line. Nothing is calculated or said before a carryover the user typed, also
when only the pensum history still has it (`typed_years_of`): an older version on another computer
can write its settings back without the entry.

Each result also notes what its year was calculated with (`calculated_with`): the pensum of the
year, the extra vacation days, the sum of the adjustments, the vacation tasks (of a member without
own ones those of the team lead), the first work day with the full-time week (`computed_for`) and
what the year itself started with (`carried`), so that each
year builds on the one that stands before it, also when two computers wrote them. When something
else applies to a past year now, it is outdated, however the change came in: also when an older
version made it. A change that is taken back before the job leaves the results as they are, except one
of the pensum. That and the extra days are in the same file as the results. The others are compared only while the last
look at their file could read it (`JustRead`), that is at the start, at each look at the folder and
for each job. A result without a note counts as calculated with what applies when
it is first read, and gets its note then.

What no note can tell makes the results `stale`, a field of each result: a late own booking,
corrected vacation bookings, "Recalculate All", an adjustment that is changed here, other typed days
and a changed pensum, which also counts after a year without a result. Such a result stays stale
until somebody who knows it has calculated it again.

Without a first work day the calculation begins with the first known carryover. One that was taken
over from an older version says nothing of what came before it, so another full-time week or
other vacation tasks leave it as it is. One that was calculated here follows. That the first work day
is lost is no reason to calculate a year again. A year in which it lay after 1 January is not
calculated at all until there is one again; the result of the first work year notes the day at once
(`remove_before_start`)
([ADR-0007](../decisions/0007-pensum-history.md), amendment 3). The card of a
member names the first year that waits, also one that was deleted meanwhile (`waiting_for_start`).

A carryover the user typed is an entry in the settings, in hours, with its days in the pensum
history (`typed_vacation`). `PersonPensum::vacation_days_into` gives the days: the typed ones while
the entry holds the hours written with them, otherwise those the hours are worth on 1 January.
`carried` notes and compares days, so a corrected pensum changes the hours of a typed carryover and
not its days.

The files of a synced folder can arrive one after the other, so a note holds only what was read.
Without `settings.json` or the team file nothing is noted for the people in it. The adjustments
stay open in the note until their file can be read. Nobody who never entered one has that file;
when it is still missing a week after the first start with a history (`pensum_history_since`), it
counts as empty (`AdjustmentsFile::Gone`), also for a computer that still has adjustments in memory.
Years that lead to a figure taken over are not compared with it. Until then an adjustment that an older version enters for a
year this version never calculated cannot be told from a late file and needs "Recalculate All".

Each computed carryover holds the vacation days per year it was calculated with; one taken over
from the files of an older version holds the number that was set at that moment. `year_inputs`
(`src/app/person.rs`) uses that number for its year again once the year is past. Another number in
the settings thus counts from the current year on; only "Recalculate All" and deleting a carryover
use it for past years.

Until the answer arrives the old values are shown with "Carryover is being updated". While a year is
outdated and no job runs, for example after an error, the note is "Carryover is not up to date"
(`carryover_note`).

## Changes of another computer

The app can stay in the tray for weeks while another computer changes the same folder. On each new
day, when a page is opened and when the window is shown from the tray, `follow_other_computers`
(`src/app/pensum/other_computers.rs`) takes over the team, the adjustments, `pensum_history.json`
and the settings:

1. What changed follows in memory: the day target, the vacation page, the fields older versions
   read, a balance on screen. A list of bookings with the old hours, or their correction, ends. An
   open form stays and is checked against the new list when it is saved.
   The profile form shows the new values, but a field in which something else is typed stays
   (`follow_profile`); a save that finds them does the same.
2. An outdated or a missing year starts the job of that person, unless one runs or the last one
   failed today; on a new day everybody's job starts anyway. When another year than before is the
   first outdated one, it starts in any case. While bookings are corrected the user's own results
   become stale at each look: the other computer calculated with half of them.
3. A file is written only when something is left to change, for example the copy of a planned pensum
   that comes into force today.

A file that is missing, damaged or half synced changes nothing in memory and is not written. The
banner says so once, and the next of these moments tries again.

A history that could not be used at the start is read again at each of these moments too
(`PensumState::read_again`). Once it is there, the app goes on as after a start with it: it
compares the results with the settings and the team, removes who was removed meanwhile, starts all
carryover jobs, last year included, and closes the banner. What is typed in the profile form stays. The
page with the usual values says when the pensum is another one than it showed.

## Setup

Without a `settings.json` in the data folder, or with a half one, the start opens the setup
(`app/setup.rs`) in place of the app. Until its last button nothing is written into the data
folder: it may be that of another computer whose files are still arriving. Only the pointer file
and the credential store are written. After a restart the setup begins with the folder again, so
that everybody sees which one it is; with a stored token the page for it is left out.

- `update_in_setup` lets through only the messages the setup needs. There are no tabs, no saves,
  no carryover jobs and no midnight split, and the tray menu has no work day.
- The folder is looked at (`setup/look.rs`) on every clock tick, when the window is shown, after the
  connection and before the last button, without a trace: a half file gets no backup.
- Only "Yes" and "Start" look in `update`, so that nothing comes between the look and what follows
  from it, for "Start" the save. All other looks, also the one of "Continue", run in a `Task`, one
  at a time: a network drive that is gone may take minutes to answer. Until it does, the buttons
  say so and do nothing.
- The notices of the window (no time zone, waiting before the end, no connection) stand above the
  page as they do above the others.
- "Continue" during a look goes on when the look answers.
- A look also reads the overtime adjustments, which the balance on the last page needs. Nothing is
  read after the other messages.
- A chosen folder that is gone is told and not created again, also the default one and also when it
  goes away during the setup (`SetupState::chosen`).
- A `settings.json` that has arrived wins over everything typed: "This folder is set up already."
  Half a file is told in place of a save. With another account than the one in use, the account of
  the settings is taken if the token has it; else the last page says what "Start" changes.
- Files of the app without settings mean that the folder may still be loading. The setup stays on
  page 1 or goes back there, also from the last page, until the settings are there or the user
  chooses "Set up anew". That choice counts for this folder and not for a pensum history that comes
  later.
- The last page shows the balance up to yesterday before anything is saved. `preview_inputs` puts
  what was typed into the settings and the history in memory, picks the years as a
  carryover job does, and puts everything back (`EasyHarvest::try_out`). The bookings go through
  `compute_years` and `load_year`, the functions behind the jobs and the pages. It is asked for
  again when what it is calculated from changes, and an answer for older values is not used.
  Without an answer from Harvest the setup can be finished all the same: after an error at once,
  else after ten seconds (`PATIENCE`), while the request goes on.
- The links on the last page lead back to the page where a line was entered (`change_on`). On a
  second computer there are none.
- "Start" looks into the folder once more, saves the history and then the settings, and reads the
  whole folder as a start does (`start_with_folder`). When a save fails, the page stays with what
  was typed. If the history was new and only the settings failed, its file is removed again
  (`pensum_history::take_back`), as it would look like the first file of another computer. It is
  moved aside and compared first, so a history that arrives in the same moment stays. When a second
  one arrives before the first is put back, the newer one stays and the other is kept as
  `pensum_history.json.other-computer`.
- After "Set up anew" today's pensum of the history stays. "Start" first copies the file to
  `pensum_history.json.before-setup`, because the new first work day can take years out.

Whoever has settings never sees the setup. After a log out they connect on the same page, with the
tabs, and confirm the values only when it is another account or person. The day the app counts from
stays then; without one the last two pages of the setup ask for it.

Whoever is logged in and has no start day sees a bar on every page until it is answered or closed
(`setup/question.rs`, `SetupReason::StartDay`). It opens the same two pages beside the tabs:

- The fields hold what the app carries into the year now. A field that still shows it stands for the
  stored value with all its digits, so whoever confirms them keeps every figure of that year.
- Page 5 compares the balance and the days left with those of today's settings, from the same
  bookings.
- An older version on another computer can write settings without the start day and the typed
  carryover. `restore_typed` (`pensum/due.rs`) takes the figure from the history then.
- `FiguresOf` (`setup/question.rs`) says whose figures the fields may show. It is only in memory.
  After a log out of the user themselves nobody can tell.
- "Back", a tab or a start day that another computer has saved end the question. Only "Start"
  writes, through `store_profile` as after a log in.
- "Count from" beside the text about years without bookings (`empty_years.rs`) opens them for another
  year, with empty fields.

## A member removed on another computer

In the merge of the team file a change made here wins over a removal made there, so any save for
a member who is gone would bring them back. Whoever changes something for a member therefore asks
`is_still_in_team` first (`src/app/team/removed.rs`), which takes over the team file. When the
member is gone, their form closes, their requests stop and the banner says that nothing was changed
for them. The answer of a carryover job is dropped without a message. Viewing a member who is gone
ends. The hours on the Projects page were counted for the old team, so they go too, also those on
their way; an open page asks for them again (`follow_changed_team`).

Their entry leaves the pensum history (`remove_entries_of` in `src/app/pensum.rs`) in two cases
only: the member is removed in this app, or they were in the team this session knew and a team file
that was really read does not have them any more. While the history cannot be read or saved, the
app remembers them until it is closed and tries again.

An entry of somebody who is not in the team is otherwise left as it is, in the file and in memory:
the two files are synced one after the other, so the team file with a new member may arrive later
than their history. The entry is used as soon as they are in the team. Adding a member by hand
starts a new one.

## After a pensum change

Saving or deleting a change in the pensum list also starts a search for what no longer fits
(`start_follow_up` in `src/app/pensum_follow_up.rs`). It reads the entries from the first changed
day, not before the first work day, to the end of next year, one year after the other.
`stale_bookings` in core finds the vacation that has a full or half day of the old hours and says
what it should have (`CorrectHours`). The list of the person names it by run of days, together with
the manual adjustments and the typed carryovers from the first changed year on. It is kept in
memory only.

A booking is compared with the hours before every change since the last list that was finished
(nothing left in it) or closed, and the search begins at the earliest day on which one of them
differs from the hours now. So a second change, for example one that fixes a typo, does not hide
what the first one found.

Bookings are corrected by group (`Group` in `src/app/pensum_follow_up/listed.rs`):

| Group | Bookings | Button |
|---|---|---|
| `Sure` | their hours fit no part of a day now | "Correct ... bookings in Harvest" |
| `MaybeRight` | as long as the other part of a day now: 4.1 h from 100 to 50 % | one per group, "Correct to 2.05 h"; the reason says when to press it |
| `FullOrHalf` | a full day of one earlier pensum, half a day of another | none, the user corrects them in Harvest |

A correction goes this way, whichever button started it
(`src/app/pensum_follow_up/correction.rs`):

1. The buttons exist for the user's own bookings, not while a member is viewed. The message names
   the group and no person, so nothing can be sent for a member.
2. Before the first request the results from the earliest past year on become stale and a running
   carryover job is stopped. Until the correction ends no job runs for the user. So the carryover
   follows also when the correction or the app ends early.
3. One booking after the other is read again and then gets its new hours, only the hours. It is
   left alone when its hours, task, date, lock or timer are no longer as listed, when it is gone,
   or when it is no vacation by the settings of that moment. Each request is a step of its own in
   `update` (`CorrectionStep`). The correction stops at the first error, and nothing more is read or
   sent after a change of another computer. In the end the list is read once more and shows what is
   left, with the reason.
4. The app remembers which part of a day each of these bookings is (`BookedPart`), with the hours it
   has: those it was listed with, and those it got once Harvest confirmed the change. Both count
   only while the outcome of a change is unknown. While the booking has these hours it is only
   compared as that part and never asked for: at half or twice the pensum it would be half or twice
   the part. With other hours someone changed it in Harvest, and it is compared like any other. For
   `Sure` this starts when the button is pressed. For `MaybeRight` it starts right before the
   change is sent and ends when Harvest refused it, so that the user can still decide otherwise.
   One case stays open: after a change without an answer the app cannot tell an edit by hand to one
   of the two hours from its own change.

What counts as vacation is one rule for the list and for each change (`VacationScope` in core): the
vacation tasks of the person, from the first work day on. After every message `update` compares it
with the one each list was read with (`follow_vacation_scopes`), because any save can also bring in
the settings of another computer. When it differs, a running correction ends its requests and the
list is read again.

What is kept, all in memory, and what ends it:

| Kept | Ends with |
|---|---|
| the list and its requests | a later save, other weekly hours, a change of another computer (nothing is sent from then on), closing it, log out, another data folder, removing the member, reading the history file anew |
| the hours before each change | the same, but they stay after a later save and a change of another computer while the list is unfinished |
| the known parts of the user's bookings | log out, another data folder, reading the history file anew |

After an error while reading, the list shows the reason with "Try again".

## The first message after midnight

`update` reads the clock before each message. When the date moved forward it runs the midnight
split, takes over what other computers wrote and copies the pensum now in force into the fields
older versions read (`follow_other_computers`), then handles the message, and only then moves an
idle day view to the new day, so a click acts on the day the user saw. The view stays when a form,
an edit or a delete question is open or the message chose a date itself. When the year changed, the
vacation, overtime, billable and projects pages go on to the new one in the same way if they showed
the last one (`follow_new_year`); a page with an open form or question stays, and so does one on
another year. The Bookings page reckons its period from the current day and loads again if it is
open.
The carryover jobs start last: all of them when the year changed, on any other new day the failed
ones and those with an outdated or a missing year. The clock tick also runs while only the tray icon is
shown (once a minute), so the tray menu follows the new day.

## Booking time (new entry)

1. The user fills the entry form (`EntryForm`: project query, hours, notes) and
   submits: `EntryMsg::Submit` runs `submit_entry` (`src/app/entry_save.rs`).
2. `submit_entry` validates the form, marks it `submitting` (so the buttons are
   disabled), gives it a request number, records the project/task use in favorites and saves
   them.
3. It starts a task that calls `HarvestClient::create_time_entry`; when the user
   typed hours and asked for a running timer it then calls `restart_timer`.
4. The result returns as `EntryMsg::Created` with the request number. On success the handler
   updates the budget figures, clears other running flags when the new entry runs, lists
   the entry if it belongs to the displayed day and closes the form that sent the request; another
   form stays open. An entry whose timer did not start counts as saved, and a banner says so.
   While impersonating, the entry is not listed: `handle` holds back what the user does
   (`is_from_user` in `src/app/read_only.rs`), but never an answer.
5. On an error the form is unlocked and shows it. `SaveError` tells a refusal (nothing was
   saved) from an unknown outcome such as a timeout: then the day is loaded again and listed
   below the form, and the text asks the user to check it before a retry. If the form is gone,
   the banner names the day.

Editing an entry takes the same path through `update_time_entry` and
`EntryMsg::Updated`. The update holds the hours only when the user changed that field, because the
entry's timer may have moved on; it always holds the note, so an emptied note is cleared.

A running entry counts with its hours at the last answer plus the time since (`live_hours` in
`src/app/booked_hours.rs`): in the day's sum, in "to book" and in Fill. The last two compare the
bookings with the recorded work time and leave out vacation; the bar and its target count it.

What is not known is not shown as a result: a personal budget has no figures until the user's own
hours are loaded, a manual budget none without the entries of its year, and a load that failed is
named on the page with its reason (`src/app/project_tracking.rs`).

A booking that Harvest does not know any more (404) counts as deleted.
The start or stop of a timer that Harvest confirms ends every line about that timer. A deletion and
the start or stop of a timer have no form. After an unknown outcome the banner says
what may have happened, never that it did not, and the shown day is loaded again (`QuickChange` in
`src/app/entry_save.rs`).

After a booking the Vacation, Billable, Projects and Bookings pages are marked stale and load again
when opened. The Bookings page also does so while it is open.

## The Bookings page

It asks Harvest for the entries of each chosen project between the two dates, three projects at a
time, without a user ID: Harvest then gives a manager or an administrator everybody's entries, and
anyone else their own and those of the people assigned to them. The page says so when the user
neither manages a project nor is an administrator (`access_notes`).

An added project loads only itself and a removed one asks nothing; the rest stays on the page.
"Refresh", another period and a stale page load all, and so does opening the page while an own timer
is in the list, because its hours go on. One message brings the answers of one load
(`BookingsMsg::Loaded`), so a project that failed is named beside the bookings of the others. A load
whose projects are all gone is stopped, and an answer to a load that is not in the list of requests
any more is dropped.

Person, text and "Only without a note" filter what is in memory
(`easy_harvest_core::bookings::list`). At first the user's own bookings are listed. Several loads of
the page can run at once, one per added project, so it has its own list of requests and its own
`Load`. Nothing of it is written to disk or to the log; log out and another account forget the
bookings and the choice.

## Booking vacation

`days_to_book` (`src/app/vacation_booking.rs`) lists the days of the range with their hours: those
from the first work day on that expect work, so a half holiday is booked with half a day. The form
announces this list and the booking sends it. `book_all_or_undo` reads the range first. Days that
would hold more vacation than their target, which the list holds too, are named, and nothing is
booked until the user presses "Book anyway".
Then it creates one entry per day. When one fails it deletes the created ones, reads the range again
and names the days that are left. One booking runs at a time, whatever form is open.

## Quitting while Harvest is being changed

Some changes are more than one request: a vacation booking, an entry with its timer, and the
correction of bookings after a pensum change. If the app ended in between, a vacation would be
booked in part without a word. `src/app/leaving.rs` therefore holds the end back.

1. `before_leaving` notes the change and appends the message that it is through. It does not depend
   on the account, because a booking goes on after a log out. A correction is no single task, so
   its state is asked instead (`is_correcting_bookings`).
2. `quit` ends the app at once when nothing is under way. Otherwise the window comes to the
   front, opened again if only the tray icon was left, and says for example "Booking your vacation. The app closes when it is
   done." On Wayland an app cannot bring its window to the front: one that is covered or minimised
   stays so. Closing the window hides it as before while there is a tray icon.
3. After every message `leave_when_done` looks whether the last change is through and then ends the
   app. If the change failed, the app stays open, because its error would close with the window, and
   the banner says why, with the days that are still booked: the form or the list with the error can
   be on another page. A downloaded version is kept: it waits for the form with the error, and
   without one for the user to press "Restart now".
4. When 60 seconds pass without a step, the app ends all the same, and after 5 minutes in any case.
   A step is a day that is booked or taken back, or an answer to a correction (`Steps`). The log then
   says that the last answer is missing and that the change may be there in part. Nothing about it is
   stored: the next start reads from Harvest what is really booked.

An answer for an account that is no longer in use is dropped, except that of a change that failed:
the user took it for done, and it can have left something in Harvest. The banner tells it, and the
app stays open after a vacation booking or an entry. When a connection is there already, a sentence before it says that it is about the account
before, or from before the change of the data folder if that brought the other account
(`on_answer_of_left_account`).

A downloaded update waits in the same way; after a failed change it is offered again. While an
update is being installed no such change starts. Changes of one request (a deletion, a timer) are
not waited for: they are either made or not, and the next start shows which. A log out of the
operating system does not wait on any system, nor does Quit (Cmd+Q) in the app menu of macOS: the
system ends the app there without asking it.

## When the tray icon is not there

Closing the window hides it only while something can bring it back. On macOS there is no tray, so
closing the window always quits, as `quit` does above. `TrayUnavailable` (the tray did
not start, or its thread has ended) opens a hidden window again, and closing it then ends the app.
On Wayland the tray thread also watches the name `org.kde.StatusNotifierWatcher` on the session bus:
GNOME has nobody there without its extension, so no icon is shown. Then closing the window ends the
app too, until the name appears (`TrayHidden`, `TrayReady`). A window that is hidden already stays
so, because GNOME takes the icons away on its lock screen as well. If they do not come back, the
message of a second start says on Linux to end the process and to start the app again. On X11 this
is not looked at: the indicator library has an older kind of icon there, and the app cannot tell
whether it is shown.

## Self-update

1. `check_for_update` (`src/app/update_check.rs`) asks the GitHub releases API for a release on
   the channel of the `update_channel` setting (`easy_harvest_update::release`), reads at most 8 MB
   of the answer and compares its tag with the running version, which the app passes in. On `Stable` it reads the latest release
   and never offers a pre-release; on `Test` it reads the release list and offers the highest
   `-beta.N` or stable tag.
   - Before each check it looks for a file `updates-off` (any content) beside the program file,
     links resolved; on macOS beside the bundle. With it nothing is asked, no version is offered and
     Settings says "Updates are managed by your IT." (`UpdateState::SwitchedOff`), until a later
     check finds the file gone. If the system does not name the program file, nothing is asked
     either; the log says so.
   - It runs at startup, then on the clock tick once 24 hours plus a spread have passed since the
     last check, also while the window is closed. The spread is chosen at random at each start (0
     to 60 minutes), so that the computers of a company do not ask at the same moment. After a
     check that failed it is one hour plus the spread, each time: a computer that starts before its
     network is up would otherwise fail every day.
   - It runs when the channel in the settings changes, by the toggle in Settings or by another
     computer. A change to `Stable` first withdraws an offered or failed test version;
     a stable one stays, because the check that follows can fail.
   - None of this happens while an update is downloaded or installed or waits for a restart; it is
     made up for if the update fails.
   - A newer release gives `UpdateState::Available` if this copy can replace itself: a file with a
     random name is created in the program folder and removed again
     (`Installation::can_replace_itself`; on macOS in the folder around the bundle). Otherwise it
     gives `AvailableByHand`: the banner names the version and says that the folder is
     write-protected, with the link to the release and no "Update now".
   - The link of the banner opens the page of the offered version, never the list of all releases,
     where a test version can stand on top (`UpdateState::release_page`).
   - No newer release gives `Idle`. After a failed check the
     state stays as it is; the reason goes to the log once and no banner is shown. A result from a
     channel the setting has since left, or one that arrives while an update is under way, is
     dropped.

   To release, push a tag `vX.Y.Z` or `vX.Y.Z-beta.N`: the release
   workflow rejects any other tag, writes the tag's version into the workspace
   version and the `Cargo.lock` member entries of its own checkout before it
   tests and builds (`scripts/apply-release-version.sh`), and publishes a `-beta.N` tag as a
   pre-release, with notes that begin with a link to the normal version
   (`scripts/prepare-release.sh`). The release is a draft until all files are uploaded, and it is
   published only if `cargo deny` passes. Cargo.toml's version is not bumped by hand and nothing is committed back. A
   stable release deletes the betas it supersedes.
2. The user chooses "Update now" (`Message::StartUpdate`): state `Downloading`. After another look
   for `updates-off`, `installer::download_bytes` fetches the platform asset and stops at the
   release's declared size (at most 64 MiB).
3. `Message::UpdateDownloaded` checks the bytes against the release's SHA-256
   digest. A mismatch ends in `UpdateState::Failed`; a match moves to
   `Installing`, once no booking is under way any more (see above) and no form is open, because
   the restart would take away what is typed. The banner names the page with the form, and its
   button "Restart now" does not wait for it (`page_with_form`, `on_update_pressed` in
   `src/app/leaving.rs`). The pages that ask for the start day count as a form. The forms of members
   count in team lead mode only: without it nobody finds them.
   After a change in Harvest that failed since "Update now", and that only the banner names, the
   version waits for "Restart now", because the restart would take the banner away
   (`is_update_left_to_user`). That goes for a deletion and a timer too, although nothing waits for
   their answer.
   The first setup holds the version back until it is finished (`must_update_wait`); the
   banner names no page then.
   So does a field that is always there in the settings while it says something else than what
   is saved, and the banner asks to save it on Settings (`has_unsaved_field`). The fields of the profile and
   of the data folder count on that page only, because opening it fills them again.
4. `install_and_relaunch` writes and syncs a temporary file next to the executable, swaps
   it in by renaming (`easy_harvest_update::swap`; the previous version stays as
   `<name>.old`), starts the new process and watches it for three seconds; on success the
   app exits (`UpdateInstalled(Ok)`). If the user has no right to replace the program, although
   the folder takes new files (`InstallError::NotAllowed`), the state is `AvailableByHand`. If any
   other step fails, or the new version ends with a
   failure in that time, the previous version is put back and the state is a retryable
   `Failed`. Only if it cannot be put back (`InstallError::RelaunchFailed`) is the state
   `UpdateState::InstalledNeedsManualRestart` (`src/app/update.rs`).
5. The new version first waits for the lock of the old one, so the three seconds show only whether
   the system can load it. `<name>.old` therefore stays until the new version has drawn its first
   window, on every system (`Message::WindowDrawn`, `remove_replaced_version`). If it fails before
   that, nothing is put back by itself: the user gives `<name>.old` the name of the program again.
