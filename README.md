# Easy Harvest

Easy Harvest is a desktop app for booking and checking your time entries in [Harvest](https://www.getharvest.com/), without the web page.

| Day | Vacation | Overtime | Settings | Team |
|---|---|---|---|---|
| <img src="docs/images/day.png" width="150" alt="The Day page with five time entries"> | <img src="docs/images/vacation.png" width="150" alt="The Vacation page with the form for a new vacation"> | <img src="docs/images/overtime.png" width="150" alt="The Overtime page with the balance of the year"> | <img src="docs/images/settings.png" width="150" alt="The Settings page with the pensum and its changes"> | <img src="docs/images/team.png" width="150" alt="The Team page with five members"> |
| What you worked and what is booked | Days used, planned and left | The balance of the year, by month | Weekly hours, pensum, carryover | For team leads: overtime and vacation of each member |

## What it does

- See, add and change your time entries for any day.
- Record start, breaks and end of your work day. You can correct past days later.
- A bar shows how much of your work time is booked in Harvest, and what is missing or too much.
- Book vacation for many days at once. Weekends and Swiss public holidays are left out, a half holiday is booked as half a day.
- See your overtime and your remaining vacation days, and correct the overtime by hand if needed.
- See the billable hours per project, for a year or a month.
- Set a budget of hours for one or more projects and see how much is used. A search finds a project, its client or a budget.
- Look through the bookings of one or more projects: your own, and those of others as far as Harvest lets you see them.
- Save templates with project, task and note for entries you book often, for example "Testing, Test Chamber 17".
- Team leads see the overtime and vacation of their members.

## Install

There is no installer, the app stays where you put it. Choose a folder you can write to, then it can update itself (Windows and Linux). All files are on the [releases page](https://github.com/Che4ter/easy_harvest/releases/latest).

The app is not signed with a certificate. That is why Windows and macOS show a warning at the first start.

When there is a new version, the app shows a banner. On Windows and Linux click **Update now** in it. If several computers share one data folder, close the app on all of them first, then update them all.

### Windows

1. Download [easy_harvest-windows-x86_64.exe](https://github.com/Che4ter/easy_harvest/releases/latest/download/easy_harvest-windows-x86_64.exe).
2. Make a folder for it, for example `%LOCALAPPDATA%\Programs\EasyHarvest`, and move the file there. `%LOCALAPPDATA%` in the address bar of the Explorer leads there.
3. Start it. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**.

If **Run anyway** is missing, your IT has to allow the app.

### macOS

Needs macOS 12 or newer and a Mac with Apple Silicon (M1 or newer). It does not run on Intel Macs. We have not tried these steps on a Mac.

1. Download [easy_harvest-macos-aarch64.zip](https://github.com/Che4ter/easy_harvest/releases/latest/download/easy_harvest-macos-aarch64.zip), open it and drag `Easy Harvest.app` to `/Applications`.
2. Start it. macOS says that it cannot check the app. Close the message.
3. Open **System Settings → Privacy & Security**, scroll down to Easy Harvest, click **Open Anyway** and confirm with **Open**.

If macOS says that the app is damaged, see [Usage](docs/usage.md#macos-does-not-open-the-app). On macOS there is no tray icon, the app cannot start with the computer, and you install updates by hand.

### Linux

Needs x86-64, glibc 2.35 or newer (for example Ubuntu 22.04 or Debian 12), GTK 3 and a running keyring (GNOME Keyring or KWallet).

1. Download [easy_harvest-linux-x86_64](https://github.com/Che4ter/easy_harvest/releases/latest/download/easy_harvest-linux-x86_64).
2. Move it, make it executable and start it:

```sh
mkdir -p ~/.local/bin
mv ~/Downloads/easy_harvest-linux-x86_64 ~/.local/bin/easy_harvest
chmod +x ~/.local/bin/easy_harvest
~/.local/bin/easy_harvest
```

The tray icon needs one more package, see [Usage](docs/usage.md#tray-icon-on-linux).

## First start

At the first start the app asks five questions, one per page. If you worked at the company before this year, have ready how much overtime and vacation you had left at the end of last year.

1. The folder for your data. On Windows the app suggests the OneDrive of your company, if you are logged in there.
2. A token, which lets the app into your Harvest account. You create it on [this page of Harvest](https://id.getharvest.com/developers). The app has a button that opens it. Copy the token right away: Harvest shows it only once.
3. Your working hours. The app suggests 41 hours a week, 100 % and 25 vacation days. Confirm this or change it. The app finds the task you book vacation on by its name. If it does not, choose the task from the list.
4. When you started at the company, and what you had left from last year. If you do not know that yet, enter 0 and correct it later in **Settings → Carryover**.
5. Whether the result is right. The app shows your values and your balance. If a line is wrong, click **Change** beside it. Nothing is saved in the folder before you click **Start**.

On a second computer wait until OneDrive has loaded the folder, then choose the same one. The app asks only for the token and shows what is set up already. If the first page says that there are no settings in the folder, see [Usage](docs/usage.md#the-folder-has-no-settings).

On Windows and Linux the app goes on when you close the window. Its icon is beside the clock, on Windows perhaps behind the small arrow. To end the app, right-click the icon and choose **Quit Easy Harvest**. On Linux without a tray icon, closing the window ends the app.

## Where your data is

Your time entries are in Harvest; your start and end times, settings, templates and budgets are files in the folder you chose. If OneDrive or Dropbox syncs this folder, your other computers have them too. The token is in the password store of the system.

## More

- [Usage](docs/usage.md): updates, pensum, vacation days, carryover, bookings, team lead mode
- [For IT](docs/it.md): rollout, addresses, proxy, switching updates off
- [Uninstall](docs/uninstall.md)
- [Security](SECURITY.md): what the app stores and sends, and how to report a security problem
- [Development](docs/development.md): build it yourself, make a release

## Licence

[GPL-3.0-or-later](LICENSE)
