> **Status (2026-12-23):** current — how to remove the app from Windows, macOS and Linux, with or without your records.

# Uninstall

Your time entries stay in Harvest. The start and end of your work days, breaks, adjustments and templates are only in the data folder. Keep it if you still need them. Look up its path first, in **Settings**.

Go through the steps in this order. After **Log out** the settings are not shown any more.

**Never delete a folder that is or holds your data folder, if you keep your records.**

## Windows

1. In the app, open **Settings** and switch **Launch at startup** to **Disabled**.
2. **Settings → Log out**. This deletes the token from the Credential Manager.
3. Right-click the tray icon and choose **Quit Easy Harvest**. Closing the window is not enough.
4. Delete the program file and what may lie beside it: the file with the same name and `.old` at the end (only after an update that did not start), `updates-off`, and after an interrupted update `.easy_harvest-update-<number>.tmp`.
5. Delete the folder `%LOCALAPPDATA%\easy_harvest` (log).
6. Delete the folder `%APPDATA%\easy_harvest` (settings). **If this is also your data folder and you keep your records, delete only `bootstrap.json` in it.**
7. Delete the data folder, if you do not keep your records.

## macOS

1. **Settings → Log out**. This deletes the token from the Keychain.
2. Close the window. This ends the app.
3. Delete `Easy Harvest.app` and, if there is one, the file `updates-off` beside it.
4. Delete the folder `~/Library/Caches/easy_harvest` (log).
5. Delete the folder `~/Library/Application Support/easy_harvest` (settings). **If this is also your data folder and you keep your records, delete only `bootstrap.json` in it.** It is the data folder unless you chose another one.
6. Delete the data folder, if you do not keep your records.

## Linux

1. In the app, open **Settings** and switch **Launch at startup** to **Disabled**.
2. **Settings → Log out**. This deletes the token from the keyring.
3. Choose **Quit Easy Harvest** in the menu of the tray icon. Without a tray icon, close the window.
4. Delete the program file and what may lie beside it: the file with the same name and `.old` at the end (only after an update that did not start), `updates-off`, and after an interrupted update `.easy_harvest-update-<number>.tmp`.
5. Delete the folder `~/.local/state/easy_harvest` (log), the folder `~/.config/easy_harvest` (settings) and the file `~/.local/share/icons/hicolor/128x128/apps/easy_harvest.png`.
6. Delete the data folder, if you do not keep your records.

## On every system

- If the data folder is synced, deleting it also deletes the data on your other computers.
- If you changed the data folder once, the earlier one still holds its files.
- If the data folder is synced, **Log out** also clears the account ID and the web address for your other computers. At its next start the app there asks for the token again. If another computer uses another account by now, its ID and web address stay.
- Last, delete the Personal Access Token at <https://id.getharvest.com/developers>, unless another computer uses it.

## If you are logged out already, or the program is gone

The entry for the start with the computer and, if you did not log out, the token are then still there. Delete them by hand:

| | Entry for the start | Token |
|---|---|---|
| Windows | in a command prompt: `reg delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v EasyHarvest /f` | Control Panel → Credential Manager → Windows Credentials: `harvest_api_token.easy_harvest` |
| macOS | none | Keychain Access: `easy_harvest` |
| Linux | delete `~/.config/autostart/easy_harvest.desktop` | in the password app of your desktop: `keyring:harvest_api_token@easy_harvest` |

An error that the entry was not found means that it was not switched on. Then go on with the step that quits the app.
