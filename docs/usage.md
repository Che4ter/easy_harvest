> **Status (2026-12-26):** current — for users: updates, data folder, working hours, pensum, vacation days, carryover, bookings, team lead mode, and help for macOS and Linux.

# Usage

- [Updates](#updates), [without a network](#without-a-network), [data folder](#data-folder), [an app that is too old](#update-easy-harvest-first), [token](#token)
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

**If several computers share one data folder, update all of them, one after the other.** Close the old version on all of them first. Update one, wait until the folder has synced, then start the next one.

The first start takes the pensum, start day, vacation days and carryover over by itself. From then on:

- What you change in an older version in pensum, start day, vacation days or carryover does not count in the new one. Enter it here again.
- An older version that still runs can undo changes of the full-time week, the vacation tasks, overtime corrections and the team. A team member you removed can come back this way.
- The new version says so when it notices it: "An older version of Easy Harvest is still used with this folder. …" An older version only says that there is an update.

If you update from v1.13.0 or older in January, read [Recalculate All](#recalculate-all) too.

### The new version does not start

If the system cannot load the new version, the app puts the previous one back.

If the new version starts but ends before its window appears, the previous one is still beside it, with `.old` at the end of its name. Delete the new file and take `.old` off the name. An update from v1.13.0 leaves no `.old` file. Then download the previous version from the [releases page](https://github.com/Che4ter/easy_harvest/releases).

## Without a network

Once a minute the app tries again to connect and to load the day you look at. The other pages load when you open them again. "Not loaded." means that there is no answer from Harvest yet.

A red banner says what did not work. It goes away when it works again, when you open another page, or when you click **×**.

## Data folder

The data folder holds your settings, pensum, vacation days, carryover, favorites, work days, templates, overtime adjustments, project budgets and team settings, as JSON files. If it is in OneDrive or Dropbox, all your computers have the same data. A change is applied to what the file holds at that moment, so the changes of two computers both stay.

`employment.json` holds what you or your company entered: start day, pensum, vacation days per year, extra vacation days and the carryovers that are fixed figures. No balance is stored. Every computer calculates it from this file and from Harvest.

You can change the folder in **Settings → Data Folder**. The app copies its files to the new folder, together with the [copies beside them](#a-copy-beside-a-file). If that folder already holds Easy Harvest data, this data is used and nothing is overwritten. The files in the previous folder stay where they are.

An empty folder is not used while the folder in use cannot be reached, or while `employment.json`, `team_settings.json` or `overtime_adjustments.json` is missing there after the app has read it, because the copy would not be complete. Connect the drive or wait for the sync, then try again.

Choose the new folder on your other computers too. Otherwise they go on with the old one, and nothing tells you.

Where the folder is if you did not choose one, and where the app keeps the rest: [Where things are](it.md#where-things-are).

### A copy beside a file

If two computers change the same file before the folder has synced, OneDrive, Dropbox and others keep one version and put the other beside it, for example `settings-PC2.json`. The app reads only the file with the right name. It names such copies in the red banner and changes nothing about them.

1. Open both files in a text editor and compare them.
2. Enter in the app what is only in the copy.
3. Delete the copy.

**×** closes the line for the copies it names, at most three. If there are more, the next ones follow when you open a page. At the next start the line comes again for every copy that is still there. A file you have copied yourself, such as `settings-old.json`, is named too. Move it to another folder.

### The folder has no settings

A folder that has files of Easy Harvest but no `settings.json` is not used, because OneDrive may still be loading it. **Settings → Data Folder** does not change to it: wait and try again, or choose an empty folder if the settings are really gone.

The first page of the setup says "There are files of Easy Harvest in this folder, but no settings." and looks again by itself. **Set up anew** there is only for settings that are really gone. Your pensum with its changes and your extra vacation days stay, and the app asks again when you started and what you had left. A copy of the file of before is kept as `employment.json.before-setup`.

### The file with your pensum is missing or damaged

If `employment.json` is damaged, cannot be read, or is not there although the folder had one, the app shows no balance. The Day page shows no target and no bar. Booking and the work day go on.

**Settings → Pensum** says what is wrong:

- **Try again** reads the file again. The app also looks by itself when you open a page.
- **Start a new history** writes a new file from what the settings and the team list still hold: the pensum from the first start of this version, for all days. What was entered since, also extra vacation days and carryovers, is lost. A file that is damaged or not complete is kept as `employment.json.corrupt`. For a missing file the app asks first, because the folder may still be syncing.

If the file only disappears while the app runs, the app goes on with what it has read and says so once. The same goes for `team_settings.json` and `overtime_adjustments.json`. When `settings.json`, `team_settings.json` or `overtime_adjustments.json` cannot be read, there is no balance either, and the app says which file it is. That stays so until the file has been read, also when it goes missing meanwhile. If the file of the team or of the corrections is really gone, restart the app. If `overtime_adjustments.json` is not there when the app starts, there are no corrections.

A team member for whom the file has no entry has no figures, and their card says why.

### Update Easy Harvest first

The folder notes in `schema.json` which version its files are for. If a newer version on another computer has changed them, this app writes nothing there and shows one page, **Update Easy Harvest first**, in place of all others. Update the app with the button on that page. It also offers test versions. **All releases** opens the releases page, **Choose another folder** leads to another one.

If `schema.json` itself is damaged, the page offers **Try again** and **Use this folder anyway**. Use the second one only if no newer version uses this folder, because this one could damage its files.

## Token

The token is in the credential store of the system: Windows Credential Manager, macOS Keychain, GNOME Keyring or KWallet. It is never written to disk in plain text. If the store is not available, the app keeps the token only until it is closed.

An old version stored the token as the plain file `harvest_token` in the data folder. The app moves it to the credential store, or leaves it out if a token is there already, deletes the file and tells you. Copies may remain in the history of a synced folder. Create a new token in Harvest and delete the old one.

## Work days and working hours

Expected hours per day are the full-time weekly hours × the pensum of that day, divided by 5. Swiss public holidays are built in. They count for the working days and when you book vacation.

A balance of half a hundredth of an hour or less is shown as 0.00, because Harvest keeps two decimals.

Entries that are locked, billed or waiting for approval in Harvest cannot be changed in the app.

**Settings → Launch at startup** starts the app when you log in (Windows and Linux).

## Pensum

**Settings → Pensum** lists the pensum since the start and every change with its date. You can enter a change ahead. Earlier days keep their pensum. If a change affects past years, their carryover follows at once, except behind a figure [taken over from an older version](#carryover).

If your pensum changed before you started with this list:

1. Add that change, with its date and the pensum since then.
2. Only then edit "since start" to the pensum before it.

### Vacation that is booked already

After a pensum change the app lists vacation that is still booked with the old hours. **Correct … bookings in Harvest** gives your own bookings the new hours.

A booking that may be right already, for example 4.1 h after a change from 100 to 50 %, is left out and has its own button. Bookings that are locked or waiting for approval, and those of team members, are only listed. The list also names manual adjustments and typed carryovers in the affected years, because they may no longer be right.

## Vacation days

Vacation days that were not taken stay days when the pensum changes.

Another number of vacation days per year counts from the current year on. A past year keeps its own. [Recalculate All](#recalculate-all) applies today's number to past years too.

If you quit the app while it books vacation, it waits until the booking is done, at most five minutes (Windows and Linux). If the booking fails, the app stays open and says why. When the computer shuts down, the app cannot wait. Then look at the **Vacation** page at the next start: some days may be missing.

## Carryover

What is left at the end of a year goes into the next one. The app calculates it each time from your start day, pensum, vacation days, corrections and bookings, so a change shows at once.

**Settings → Carryover** lists what each year starts with. Three kinds of figures can stand there:

- **Calculated.** The normal case. It has no buttons.
- **Entered by you.** The figure your company gives you, or what you had left before you started with the app: vacation in days, overtime in hours. Use a minus for days you took too many or hours you owe. It counts in place of the calculated one, also after **Recalculate All**. The days stay the same when the pensum is corrected.
- **Taken over from an older version.** It is what v1.13.0 showed, and it stays until you remove it. If you change something before it, a banner says that the change is not in it.

A fixed figure has a delete button. Without the figure the year is calculated.

### Past years

The app reads your past years from Harvest at each start and once a day. Until they are there, the pages show "Loading earlier years…" in place of the balance. If Harvest does not answer, they show "Earlier years are missing" with **Refresh**, and the app tries again by itself. **Refresh** also reads again what was changed in Harvest itself. In team lead mode the same applies to each member, one after the other, so the first time takes a while.

### Since when the app counts

The app has to know since when to count. Without that nothing is calculated: only the fixed figures count, and a year without one starts with 0. A yellow bar asks at every start until you answer. Click **Answer**, check the figures and click **Start**. Years before that day show no balance.

In the year of that day you get the share of your vacation days that is left from it on. Vacation booked in Harvest earlier in the same year is still deducted.

You can change the day later in **Settings → Counts from**, but not empty it.

If almost nothing is booked in Harvest for the first years, the app counts missing hours for them. It says so on the **Overtime** page and in **Settings → Carryover**. Click the button below the text, for example **Count from 2024**.

### Recalculate All

This button in **Settings → Carryover** removes the figures taken over from an older version, except the one of your first year, and gives all past years today's vacation days per year. Figures you typed or confirmed at the yellow bar stay. Without a [start day](#since-when-the-app-counts) the button changes nothing.

**First enter earlier changes of your pensum with their date.** Without them the app calculates all years with today's pensum, and the overtime is wrong.

You need the button in these cases:

- You updated from v1.13.0 or older in January. The app takes over the carryover that the old version calculated on 1 January. What you book for December afterwards is missing in it. Press the button once when December is complete.
- The app says that a change is not in a carryover, and names this button.
- Something was changed in Harvest itself before a figure taken over from an older version.

Team leads press it on the card of each member too.

## Extra vacation days

**Vacation → Extra vacation days** is for days that count once, for example 5 days for a service anniversary. A negative number takes days away. Each entry has a year, and what is left is carried over. For a team member the list is on their card in the settings.

**If you raised the vacation days per year for such days before, the days would count twice.** Set them back first, then add the entry. For a past year press [Recalculate All](#recalculate-all) afterwards.

v1.13.0 and older do not count the extra vacation days.

## Bookings

The **Bookings** page shows what is booked on one or more projects. You cannot change anything there.

Choose a project first. The page begins with your own bookings of this month. Choose **Everyone** or another person to see the others. Harvest decides whose bookings you see. You can also search in notes and tasks, or show only bookings without a note. A click on a booking of yours opens that day.

## Team lead mode

**Settings → Team Lead Mode** adds the **Team** page. Only Harvest administrators see this switch.

- Add the members in the settings, each with their pensum. They start with your number of vacation days per year. The app looks in Harvest for the day of their first booking and enters it as **Counts from**. Check it on their card: it can be changed, but not emptied. The Team page shows their overtime and their vacation booked and remaining, calculated from their Harvest entries.
- If a member's entries are still in the folder when you add them again, they count again. The app says so if another pensum is typed.
- A member has the same list of pensum changes as you. What you enter there does not change the member's own app.
- A member without own vacation tasks uses yours.
- **Impersonate** shows the app as this member sees it, read-only. You cannot book or change anything for the member.
- A project budget can count the hours of **Me + team**.

The app shows only what Harvest gives to your token. The names and values of the members are stored in `team_settings.json` and `employment.json` in your data folder. Whoever can read this folder can read them. The app does not tell the members.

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
