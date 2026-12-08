# DecurseForge

DecurseForge manages World of Warcraft add-ons in a native Rust desktop app. The tray uses a separate process and only starts the egui window when opened.

## Run locally

```sh
cargo build --release --workspace --locked
```

Open `target/release/wowforge-ui` to configure the app or run `target/release/wowforge-tray` to leave it in your system tray. On Windows, both binaries have an `.exe` extension. Place both binaries in the same directory if you move them. On Linux, the tray uses StatusNotifierItem over the desktop D-Bus session. The UI uses OpenGL and X11 or Wayland. File dialogs use the desktop portal.

Add your World of Warcraft directory under **Settings**. DecurseForge detects Retail, WoW: Forever, Classic, Classic Era, TBC / Anniversary, and the PTR and Beta directories. For CurseForge, enter a key from [the CurseForge Console](https://console.curseforge.com/) in Settings for the current session, or set `CURSEFORGE_API_KEY` before launching the UI or tray.

## Add-ons and files

- The library checks for updates per installation. Discover supports CurseForge search, GitHub repository URLs, the WoWInterface catalog, and the Tukui catalog including ElvUI.
- When a CurseForge publisher requires browser downloads, DecurseForge looks for the same release from the project's linked GitHub repository or an author-matched WoWInterface project. If it finds no matching package, **Open on CurseForge** opens the official file page. DecurseForge watches Downloads for that ZIP and offers an install confirmation. You can also choose or drop a ZIP.
- When opening an installation with an empty library, DecurseForge looks for `AddonGameInstance.json` in the flavor directory and its Interface folders. Settings also lets you locate the file manually. The import reads existing folder ownership and does not change the CurseForge file.
- Installs stage files and rename directories inside the selected installation. Updates can replace only folders owned by that add-on. An interrupted update is rolled back on the next access if it did not commit. **Back up WTF** saves a separate ZIP with settings and SavedVariables.
- Catalog compatibility depends on metadata provided by each source. Use a ZIP built for your client if the catalog does not identify a compatible PTR or Beta package.

## Design preview

```sh
cargo run -p wowforge-ui -- --demo
cargo run -p wowforge-ui -- --demo --discover
```

The preview shows example local installations and version history from the CurseForge catalog. It runs without a WoW installation or API key. Add-on artwork loads from the publisher's catalog.
