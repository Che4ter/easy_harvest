> **Status (2026-12-29):** history — shipped in 286865b; design of the first-time setup and of the question about the start day (ADR-0007)

# First-time setup: design

**Date:** 2026-12-23 · **Status:** built, waits for the next release · **Size:** feature, six tasks

## Why

Connecting works, but most people who did not start this year end with a wrong balance and are not told.
Many people will set up the app alone. The setup shall be clear and keep mistakes to a minimum: ask only what the app cannot know,
show a usual value as a sentence to confirm, give no default to what differs for everyone, show the result before saving.

## The setup

Five pages, one question each, "Step 2 of 5" on top. The owner's third step is split in two, because existing users get its second half
too. No tabs until it is finished. Enter does what the orange button does, but on page 3 only in the fields of "No, change".

**1 Folder** · `Where shall your data be stored?` · `Your start and end times and your settings are files in this folder. In OneDrive they are backed up, and a second computer can use them too.`

    [ C:\Users\chell\OneDrive - Aperture Science\EasyHarvest ] [Browse…]                              [Continue]

A setup that is not finished always begins here, with the chosen folder filled in; with a stored token page 2 is left out.

Files of the app but no settings: "Continue" is off. `There are files of Easy Harvest in this folder, but no settings. OneDrive may still be loading: then wait, this page looks again by itself.` `[Set up anew]` is for settings that are really gone. If such files come later, the setup goes back to this page.

If the folder is outside a known company OneDrive: `This folder is not in your company OneDrive. If this computer is lost, your start and end times are lost too.`

**2 Connect** · `Connect to Harvest`

    1. Open the Harvest page and log in.        [Open the Harvest page]   id.getharvest.com/developers
    2. Create a personal access token there.
    3. Copy it now. Harvest shows it only once.
    4. Paste it here.  [ ••••••••••••••• ]                                                     [Back] [Connect]

The account ID is not asked for: the app asks Harvest which accounts belong to the token. One Harvest account: taken. Several:
`Which account do you use for work?` with a button per name, with the number when two names are equal. Page 3 then begins with
`Connected as Chell Johnson, Aperture Science.` and the link `Not you?`, which leads back and asks for the account again (`ask_for_account`).

**3 Work** · `Is this right for you?`

    A full-time week is 41 hours.
    Your pensum is 100 %, so you work 41 hours a week.
    You have 25 vacation days a year.
    You book vacation in Harvest on "Vacation" (Aperture Science, Absences).
    If your pensum changed this year, today's counts here. Add the change later in Settings → Pensum.
    [Back]                                           [No, change] [Yes, 100 % and 41 h a week]

"Back" leads to page 1. Enter does nothing here, and **the Yes button names the values**: it cannot be read without checking them.
"No, change" shows the fields `Full-time hours a week`, `Your pensum`, `Vacation days a year`, with the live line `You work 25.2 h a week: 60 % of 42 h.`
The task is preselected if exactly one fits by name. Otherwise the fourth line is the question `On which task do you book vacation?`
with the list, those that fit first, and `My task is not in the list`; Yes is off until it is answered.
With more tasks than fit without scrolling (three) there is a search above the list: `Search task, project or client…`. It matches like the search on the Projects page
(several words, no accents, any case) and so does the one in Settings → Vacation task. Nothing found: `No task matches "…".` The chosen task stays chosen, Enter does nothing. The list keeps its height, so the field does not move while somebody types.
"No, change" shows this list too, so a wrong guess can be corrected. After `My task is not in the list` that button is marked and the page says `Choose your vacation task later in Settings → Vacation task.`

**4 Start** · `When did you start at this company?` · `[ Before 2026 ]  [ In 2026 or later ]`

- *Before:* `The app counts from 1 January 2026. What did you have left on 31 December 2025?` `Overtime [ ] hours` (`Missing hours with a minus, for example -4.5`),
  `Vacation [ ] days`, `Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover.`
- *Later:* `Your first work day [DD.MM.YYYY]`. `Overtime and your vacation days count from this day. Vacation booked earlier in that year is deducted too.`

**5 Check** · `Is this right?`

    You work 25.2 h a week: 60 % of 42 h.                                                          Change
    You have 25 vacation days a year. You book them on "Vacation".                                 Change
    The app counts from 1 January 2026, with 12.5 h overtime and 3 vacation days from before.      Change
    By yesterday that gives +12.5 h overtime. 10 vacation days are booked this year, 18 are left.
    Closing the window does not end Easy Harvest. Its icon stays beside the clock, perhaps behind the small arrow.
                                                                                             [Back] [Start]

The balance comes from the bookings in Harvest, before anything is saved. More than 100 h away from what was brought along, or below 0 days, it is red:
`That is unusual. Check the start day, the hours and the pensum.` If it fails: `The balance cannot be calculated now: … You can start anyway.`
"Start" waits for it, but not longer than 10 seconds: `Harvest answers slowly. You can start anyway.`

`Change` looks like `Not you?` and has the same right edge. The first two lead to page 3 with the fields of "No, change" open and filled, the third to page 4. What was typed stays,
the main button leads forward as usual, and the balance is calculated again. On a second computer there are no links: the page shows what the settings hold, and they are changed in the settings later.
A carryover typed before the start day was known counts, so the third line says it too.

**Summary or hints?** Both. A value that cannot be right is refused at its field. One that is only wrong for this person shows in the
result: -1004.5 h means a wrong start day, 0 days booked a wrong task. Sentences alone would not show that.

| Wrong | Text |
|---|---|
| token digits only | `This looks like the account ID. Paste the token.` |
| account without Harvest | `This token belongs to an account without Harvest, for example Forecast only. Log in to Harvest with your work address and create the token there. No Harvest account was found for this token. Do you know your account ID? Enter it here. It is on the same page as the token, under Harvest, not Forecast.` (the field appears; without a Forecast account in the answer the text begins with "No Harvest account") |
| accounts not found | `The app could not find your account by itself: …. Enter the account ID too. It is on the same page as the token, under Harvest, not Forecast.` (the field appears) |
| token or ID refused | `Harvest does not accept this. Copy the token again, or create a new one.` · with the ID typed: `… Check the token and the account ID.` |
| hours · pensum · days | `Enter the hours of a full-time week, for example 41 (at most 60).` · `Enter your pensum from 1 to 100.` · `Enter whole days from 0 to 60.` |
| left over | `Enter the hours, or 0.` · `Enter the days, or 0.` · out of range: `Enter -1000 to 1000 hours.` · `Enter -100 to 100 days.` (less than 0: too many days taken) (comma or point) |
| first work day | `Enter the day like 01.07.2026.` · before this year: `That is before 2026. Choose "Before 2026" above.` · before 1950: `Enter a year from 1950 to 2100.` · `This day is more than a year away. Check the year.` |
| nothing saved | `Could not save in this folder: <reason>. Check the folder, then press "Start" again.` (on page 3 `… then press the button again.`) The reason: `you may not write there`, `the disk is full`, `it is not there any more`, else as the system names it |
| list slow · failed · empty | `Loading your tasks from Harvest…` · `The tasks could not be loaded: …` [Try again] [Go on without] · `No projects are assigned to you in Harvest. Ask your project lead.` |
| folder | `You may not write to this folder. Choose another one.` · gone: `The folder … is not available. Connect its drive or start OneDrive, or choose another folder.` |

What is wrong on page 4 stands below its field, and the field has a red border. Numbers may be copied from Word or Excel: − and – are a minus, ' and ’ and thin spaces separate thousands (here and in Settings → Carryover).

## What is stored

- **Start:** `first_work_day` is the typed day or 1 January. **What was left:** a typed carryover into that year, the existing entry in
  `settings.json` with `is_user_defined`. It wins over every calculation, "Recalculate All" keeps it, and v1.13.0 understands it.
- **Vacation in days:** the old entry has only hours, so 3 days at 60 % would become 1.8 when the pensum is corrected to 100 %.
  `pensum_history.json` therefore gets, per person, `"typed_vacation": {"2026": {"vacation_days": 3.0, "holiday_hours": 15.12}}`. The days
  count while the hours equal those of the old entry; when an older version typed others, those win.
- **v1.13.0 on another computer** writes the whole `settings.json` it has in memory when a setting changes there, so the start day and the typed
  entry are gone. The overtime is therefore kept beside the days, as `"overtime_hours"`.
  When neither a start day nor the entry is in the settings any more, the figure comes back from there and the bar asks again. What was typed last
  counts: another figure replaces the kept one, and "Delete" removes it too.
- **See and correct later:** Settings → Carryover gets its form back: year, days, hours, "entered by you", Edit, Delete.
- **Not finished:** nothing is written into the data folder before "Start". A folder without `settings.json` is a setup that is not finished;
  the chosen folder (in the pointer file on this computer) and the token are kept, the rest is asked again. No new field, no default on disk.
- **Just before "Start"** the app looks into the folder again. If `settings.json` is there now (OneDrive was slower), it is taken over, nothing
  typed is saved, and page 5 says `This folder is set up already.` Files without settings lead back to page 1 in place of a save.
- **"Set up anew" with a history:** its pensum of today goes into `settings.json`. The file is copied to `pensum_history.json.before-setup` first, because years before the new first work day leave it.
- **The looks** on the clock and the one of "Continue" run in a `Task`, one at a time. They also read the overtime adjustments for page 5. "Continue" during a look goes on when the look answers. While a drive does not answer, the buttons say `This folder does not answer. Check its drive or OneDrive, then try again.`

| Rejected | Because |
|---|---|
| an adjustment and extra vacation days on 1 January | nothing new to store, but both would add to a balance calculated later instead of replacing it, and the pages would not call it "from last year" |
| the days in `settings.json` | v1.13.0 deletes fields it does not know |
| a mark `setup_unfinished` in `settings.json` | it puts default values into a synced folder; on a second computer whose folder was still empty they met the real ones, and the typed start day replaced the real one (review of Task 1) |
| typing the account ID, prepared company file | owner decisions |

**When.** "This year" is the year in which page 4 is opened, also when midnight passes afterwards. *23 December, nothing known:* 1 January 2026 and 0; the hours of 2026 come from
Harvest. When the company names its figure in January, it is entered into 2027 in Settings → Carryover and wins. *February, last year known:*
1 January 2027 and that figure. *The app ends in the middle:* it opens at page 1 again, the folder and the token are kept.
A chosen folder that is gone is told on page 1 and not created again, also the default one and also when it goes away during the setup. Somebody new has none yet; "Continue" creates it.
*Second computer:* folder, token, page 5 with `This folder is set up already.`; nothing is asked. With another account than in the settings of
the folder: the one of the settings if the token has it, else page 5 says `This folder was set up with another Harvest account. Start uses Black Mesa from now on, on all your computers.`
If the settings disappear on page 5: `The settings are not in this folder any more. OneDrive may still be loading: then wait, this page looks again by itself.`
Half a `settings.json`: `The file … is not complete. OneDrive may still be loading it: then wait, this page looks again by itself. If it stays like this, rename the file.`, with the path. If the chosen folder is in OneDrive and empty, page 1 says:
`Do you use Easy Harvest on another computer already? Then wait until OneDrive has loaded this folder.`

## People who use the app already

**No start day (C1).** A yellow bar on every page: `Easy Harvest does not know from when to count. Without that nothing is carried into a new year.` `[Answer]`.
Until then everything works and shows as today. The bar can be closed until the next start. It opens pages 4 and 5, without "Step 4 of 5" and beside the tabs, and is gone once answered.
"Back" on page 4 and every tab lead out again without a change. It is not shown while the settings or the pensum history cannot be read, nor above the data of a team member.

- The year is this one if something is carried into it, else the one before if something is carried into that one, else the first year this version ran.
  What the app carries into it now is in the fields: `The app has used these values until now.` (in place of "Nothing left: enter 0 …"). When that is
  nothing: `Until now the app carried nothing into 2026. Enter what you had left, or 0.` A figure that changes while the page is open changes in a field nobody has touched. Whoever confirms them keeps the balance to the last digit, also when a value is
  beyond what can be typed. Whoever answers only in January gets the figures of the year before unchanged, and what it left is now carried into the new one.
- After a log in without a start day the fields hold the same. They are empty, and page 5 compares nothing, when it is known to be another person: another account, or another
  user of the same one. Whoever comes back to the first account before the app is closed finds the figures again. After a log out, or when nothing
  tells who used the app, page 4 says instead of "The app has used …": `These values are from the settings in this folder. If somebody else used them, enter your own.`
- Page 5 compares: `By yesterday that gives +17.6 h overtime, as until now.` or `By yesterday that gives +5.0 h overtime. Until now it was +17.6 h.` When other days are left: `… 7.6 are left. Until now it was 30.` Nothing is saved before "Start".
- Price: years before the start show no balance any more. Page 4 says so: `Earlier years are not calculated any more.`

**Counted years without bookings (C2).** On the overtime page and in Settings → Carryover: `Almost nothing is booked in Harvest in 2012 to 2023, so the app counts missing hours for these years.` For one year: `… in 2022, so the app counts missing hours for this year.`
`[Count from 2024]` below it opens the same two pages, with "Before 2024" chosen and empty fields; a team member has the text without the button. It is found from the stored results (less than 5 % of the expected hours), without requests. Nothing changes by itself.
A year in which nothing is expected, as after a first work day on its last weekend, is skipped. No text when a carryover is typed for one of these years or a later one, or when less than four weeks are missing. A result of v1.13.0 is compared with a full-time year, because nobody knows the pensum it was calculated with.

**Team members.** Both warnings on the member's card, as text, the first only while nothing is carried into this year: `No start day: nothing is carried over for this person. Enter the day they started, or 1 January of this year.`
The date found from the first booking stays. No form for what they bring along; an adjustment and extra vacation days do it.

**Settings.** "First work day" is now `Counts from`, here and on the member's card, `The day you started, or 1 January of the year from which the app shall count.` It cannot be emptied again.
While no day is stored: `1 January keeps what is carried into that year. You can change or delete it under Carryover below.` It is saved as in the bar and stands in Settings → Carryover. Any other day, and a day that replaces another one, bring nothing along.
A new token needs no account ID; the known account is kept if the token has it. "Connection" has `Use another account`, which asks again; it is hidden when the token is known to have only one account.
Another account or another person starts without the data of the one before: what log out clears of the account is cleared here too. What the user entered stays. The profile page is left out only when the same person connects again.
The settings are common to all computers with the same data folder, the token is not. When another computer changes the account, this one goes on with its own, and a banner says `The Harvest account was changed on another computer. Connect here too.` with `Open settings`. "Connection" is at the top then and shows the account in use. After a log out on another computer this one goes on until it is closed; at its next start it asks for the token.
The list of projects in `cache/` says whose it is. Another one is ignored.

## The account lookup

`GET https://id.getharvest.com/api/v2/accounts` with the token in the header, no account ID. HTTPS only, no redirect is followed, so the token reaches no other
host; the answer is not stored. Harvest documents the address for logins of other programs only. The owner tried it with a
real personal access token: status 200; what the answer holds was not looked at. So every failure, also "401", leads to the ID field and never to "wrong token".
The names of the products (`harvest`, `forecast`) are known from the documentation only. So an answer without a Harvest account leads to the ID field too. An account of an unknown
product is not offered; the log gets the number of them and the product names, cut to 60 characters, nothing else of the answer. IT has to allow one more address; without it everything works with the field.

## What can go wrong

- *The save fails:* page 5 stays with the reason, the setup is not finished. The history is saved before the settings. When only the settings fail, the app takes its own history file away again, so that nobody
  takes it for the first file of another computer: it is moved aside, compared byte by byte with what the app wrote, and only then deleted. A history of OneDrive that came in between stays. A history that was there before gets back what it said.
  One press of "Start" saves as soon as the cause is gone, also after a restart.
- *The pensum history is damaged:* page 3 shows the two known ways out and goes on after one of them.
- *The data folder is missing at the start:* page 1 with today's text; the same path is refused while it is missing, so no empty folder hides the real one.
- *v1.13.0 opens the folder of an unfinished setup:* it is empty, so v1.13.0 shows its own wizard.

## Small fixes first, and what is left out

**Small fixes (task 1):** I3 (settings), I6, I7, M4 to M7, M9, M11. C4 is fixed already. I1, I8, M2, M3 come with the account lookup.
**Left out:** M1 for buttons (iced buttons take no focus; Enter works). M8 (v1.13.0 cannot read a half number). M10 (harmless). M12 (a project of its own). I5 beyond the text on page 5
(a note at the first close needs system notifications; a second start that opens the window needs a channel between two programs).
**Not part of it:** a word on the region of the public holidays, a company file, a login in the browser, days or hours that expire.

**To test on a real account and on Windows:** what the lookup answers to a personal token (it accepts one: status 200); the answer to a wrong ID; the company OneDrive folder.
