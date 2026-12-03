# Changelog

## Unreleased

- Vigil uses far less memory, and no longer grows over time. Its own process stayed near 40 MB over an hour, where 0.4.0 grew from 40 MB to 92 MB and kept going.
- Closing the window with the menu bar icon on now frees the window's memory too. Vigil in the menu bar alone uses about 50 MB in all, down from over 200 MB.
- A hidden or covered window, the Inspector and Settings no longer receive the full process list every update.

## 0.4.0

- Vigil opens on a new Overview: a one-line answer to "is my Mac OK?", any open alerts with their fixes, a card per resource with its top apps, and the last 24 hours.
- A sidebar replaces the tabs. Each view shows its live number, and the sidebar can be hidden from the toolbar.
- Helper processes count toward their app on the Overview, so Chrome's renderers count as Chrome.
- Alerts is now a page in the sidebar. View menu: Overview is ⌘0, Alerts is ⌘8.

## 0.3.0

- Vigil now updates itself from GitHub Releases. Turn it off in Settings → General → Updates.
- New columns: Compressed Mem and Ports on the Memory tab, App Nap on the Energy tab.
- Alerts are only shown for apps Vigil can fix, and a repeated alert replaces the older one.
- When a newer helper ships with the app, Vigil offers to update it.
- The alerts popover is easier to read in dark mode.
