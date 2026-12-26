> **Status (2026-12-23):** current — for users: updates, data folder, working hours, pensum, vacation days, carryover, bookings, team lead mode, and help for macOS and Linux.

# Usage

- [Updates](#updates), [without a network](#without-a-network), [data folder](#data-folder), [token](#token)
- [Work days and working hours](#work-days-and-working-hours), [pensum](#pensum), [vacation days](#vacation-days), [extra vacation days](#extra-vacation-days)
- [Carryover](#carryover), [Recalculate All](#recalculate-all)
- [Bookings](#bookings), [team lead mode](#team-lead-mode)
- [macOS does not open the app](#macos-does-not-open-the-app), [tray icon on Linux](#tray-icon-on-linux)

## Updates

The app asks GitHub for a newer version at the start and once a day while it runs. If GitHub could not be reached, it asks again an hour later. It installs nothing on its own.

- Windows and Linux: a banner offers the version. **Update now** downloads it, compares its SHA-256 checksum with the one GitHub names for the file, replaces the program and restarts it. If a form is open, the update waits until you close it, and the banner names the page. It also waits during the first setup, and while something typed in the settings is not saved. **Restart now** does not wait, and what you typed is lost. If a change could not be made in Harvest while the update was loading, the app does not restart by itself, so that you can read why.
- macOS: a banner links to the page of the new version. Install it by hand, as [the first time](../README.md#macos).
- Write-protected folder: if the app may not write to its program folder, the banner says so and links to the page of the new version. Your IT, or you with the needed rights, replaces the program.

**Settings → Receive test versions** also offers versions that are not finished (`-beta.N`). The setting is stored in the data folder, so it counts for every computer that uses this folder.

A check that fails shows no message. The reason is in the [log](it.md#where-things-are). Your IT can [switch updates off](it.md#switching-updates-off).

### Several computers

**If several computers share one data folder, close the old version on all of them first, then update them all.** A v1.13.0 that still runs overwrites the settings, the team and the overtime adjustments. What you entered in the new version is then lost.

If you update from v1.13.0 or older in January, read [Recalculate All](#recalculate-all) too.

### The new version does not start

If the system cannot load the new version, the app puts the previous one back.

If the new version starts but ends before its window appears, the previous one is still beside it, with `.old` at the end of its name. Delete the new file and take `.old` off the name. An update from v1.13.0 leaves no `.old` file. Then download the previous version from the [releases page](https://github.com/Che4ter/easy_harvest/releases).

## Without a network

Once a minute the app tries again to connect and to load the day you look at. The other pages load when you open them again. "Not loaded." means that there is no answer from Harvest yet.

A red banner says what did not work. It goes away when it works again, when you open another page, or when you click **×**.

## Data folder

The data folder holds your settings, pensum history, favorites, work days, templates, overtime adjustments, project budgets and team settings, as JSON files. If it is in OneDrive or Dropbox, all your computers have the same data. A change is applied to what the file holds at that moment, so the changes of two computers both stay.

You can change the folder in **Settings → Data Folder**. The app copies all files to the new folder. If that folder already holds Easy Harvest data, this data is used and nothing is overwritten. The files in the previous folder stay where they are.

Choose the new folder on your other computers too. Otherwise they go on with the old one, and nothing tells you.

Where the folder is if you did not choose one, and where the app keeps the rest: [Where things are](it.md#where-things-are).

### The folder has no settings

If the first page of the setup says that there are files of Easy Harvest in the folder but no settings, OneDrive may still be loading. Wait. The page looks again by itself. **Settings → Data Folder** does not change to such a folder either: try again later, or choose an empty folder if the settings are really gone.

**Set up anew** is only for settings that are really gone. Your pensum stays, and the old history is kept as `pensum_history.json.before-setup`.

## Token

The token is in the credential store of the system: Windows Credential Manager, macOS Keychain, GNOME Keyring or KWallet. It is never written to disk in plain text. If the store is not available, the app keeps the token only until it is closed.

An old version stored the token as the plain file `harvest_token` in the data folder. The app moves it to the credential store, or leaves it out if a token is there already, deletes the file and tells you. Copies may remain in the history of a synced folder. Create a new token in Harvest and delete the old one.

## Work days and working hours

Expected hours per day are the full-time weekly hours × the pensum of that day, divided by 5. Swiss public holidays are built in. They count for the working days and when you book vacation.

A balance of half a hundredth of an hour or less is shown as 0.00, because Harvest keeps two decimals.

Entries that are locked, billed or waiting for approval in Harvest cannot be changed in the app.

**Settings → Launch at startup** starts the app when you log in (Windows and Linux).

## Pensum

**Settings → Pensum** lists the pensum since the start and every change with its date. You can enter a change ahead. Earlier days keep their pensum. If a change affects past years, their carryover is calculated again.

If your pensum changed before you started with this list:

1. Add that change, with its date and the pensum since then.
2. Only then edit "since start" to the pensum before it.

### Vacation that is booked already

After a pensum change the app lists vacation that is still booked with the old hours. **Correct … bookings in Harvest** gives your own bookings the new hours.

A booking that may be right already, for example 4.1 h after a change from 100 to 50 %, is left out and has its own button. Locked bookings and those of team members are only listed. The list also names manual adjustments and typed carryovers in the affected years, because they may no longer be right.

## Vacation days

Vacation days that were not taken stay days when the pensum changes.

Another number of vacation days per year counts from the current year on. A past year keeps the number it was calculated with. If an older version calculated it, it keeps the number set at the first start of this version. [Recalculate All](#recalculate-all) applies today's number to past years too.

If you quit the app while it books vacation, it waits until the booking is done, at most five minutes (Windows and Linux). If the booking fails, the app stays open and says why. When the computer shuts down, the app cannot wait. Then look at the **Vacation** page at the next start: some days may be missing.

## Carryover

What is left at the end of a year goes into the next one. The app calculates it.

**Settings → Carryover** takes the figure your company gives you, or what you had left before you started with the app: vacation in days, overtime in hours. Use a minus for days you took too many or hours you owe. This figure counts in place of the calculated one, also after **Recalculate All**. The days stay the same when the pensum is corrected.

If you change something in the app for a past year, the carryover follows at once. If it was taken over from an older version, it does not follow. The app says so, and what to do. A figure you typed stays without a message. What was booked late for last year in Harvest itself follows on the next day.

### Since when the app counts

The app has to know since when to count. Without that nothing is carried into a new year. If it does not know, a yellow bar asks at every start until you answer. Click **Answer**, check the figures and click **Start**. Years before that day show no balance any more.

You can change the day later in **Settings → Counts from**.

If almost nothing is booked in Harvest for the first years, the app counts missing hours for them. It says so on the **Overtime** page and in **Settings → Carryover**. Click the button below the text, for example **Count from 2024**.

### Recalculate All

This button in **Settings → Carryover** calculates all years again, with your list of pensum changes and today's vacation days per year. Figures you typed stay.

**First enter earlier changes of your pensum with their date.** Without them the app calculates all years with today's pensum, and the overtime is wrong.

You need the button in these cases:

- You updated from v1.13.0 or older in January. The app takes over the carryover that the old version calculated on 1 January. What you book for December afterwards is missing in it. Press the button once when December is complete.
- The app says that a change is not in the carryover, and names this button.
- Something was changed in Harvest itself for a year before last year.

Team leads press it on the card of each member too.

The button does not change figures that you confirmed when you answered the yellow bar: they count as typed. If the app does not know [since when to count](#since-when-the-app-counts), the button also leaves the first carryover as it is. Correct these figures in **Settings → Carryover**.

## Extra vacation days

**Vacation → Extra vacation days** is for days that count once, for example 5 days for a service anniversary. A negative number takes days away. Each entry has a year, and what is left is carried over. For a team member the list is on their card in the settings.

**If you raised the vacation days per year for such days before, the days would count twice.** Set them back first, then add the entry. For a past year press [Recalculate All](#recalculate-all) afterwards.

v1.13.0 and older do not count the extra vacation days. On the same data folder they leave the list as it is.

## Bookings

The **Bookings** page shows what is booked on one or more projects. You cannot change anything there.

Choose a project first. The page begins with your own bookings of this month. Choose **Everyone** or another person to see the others. Harvest decides whose bookings you see. You can also search in notes and tasks, or show only bookings without a note. A click on a booking of yours opens that day.

## Team lead mode

**Settings → Team Lead Mode** adds the **Team** page. Only Harvest administrators see this switch.

- Add the members in the settings, each with pensum, vacation days and the day from which the app counts (**Counts from**). The app calculates their carryover. The Team page shows their overtime and their vacation booked and remaining, calculated from their Harvest entries.
- A member has the same list of pensum changes as you. What you enter there does not change the member's own app.
- A member without own vacation tasks uses yours.
- **Impersonate** shows the app as this member sees it, read-only. You cannot book or change anything for the member.
- A project budget can count the hours of **Me + team**.

The app shows only what Harvest gives to your token. The names and values of the members are stored in `team_settings.json` and `pensum_history.json` in your data folder. Whoever can read this folder can read them. The app does not tell the members.

## macOS does not open the app

The app is not signed with a certificate, so macOS says that it cannot verify the developer, or that the app is free of malware. The [steps](../README.md#macos) are in the README. You may have to repeat them for each new version. A managed Mac can forbid it. Then your IT has to allow the app.

If macOS says instead that the app **is damaged**, there is no **Open Anyway**. Then remove the mark that the browser gave to the download, and start the app again:

```sh
xattr -dr com.apple.quarantine "/Applications/Easy Harvest.app"
```

Do this only with a file from the [releases page](https://github.com/Che4ter/easy_harvest/releases/latest).

The steps follow [Apple's description](https://support.apple.com/en-us/102445). We have not tried them, nor the command, on a Mac with this app.

## Tray icon on Linux

Without a tray icon the app ends when you close its window (GNOME on X11: see below).

The icon needs `libayatana-appindicator3` or `libappindicator3`.

GNOME on Wayland shows tray icons only with the extension [AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/).

GNOME on X11 needs it too, but there the app cannot tell whether the icon is shown. If you closed the window and there is no icon, end the process `easy_harvest` and start the app again.
