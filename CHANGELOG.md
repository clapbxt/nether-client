# Changelog

What changed in each release, newest first. Add a line under **Unreleased** in the same pull request as the change:
what a player or developer notices, not how it was done. The commit messages hold the details. At release, the
Unreleased lines move under the new version (see [Releasing](docs/develop/releasing.md)).

This is the launcher's changelog. The in-game client has its own, in
[clapbxt/nether-agent](https://github.com/clapbxt/nether-agent/blob/main/CHANGELOG.md).

## Unreleased

## 0.5.0

### Launcher
- **The Nether client is a mod now, nothing else.** The launcher no longer bundles or injects the in-game client.
  It is the Nether Client Fabric mod from Modrinth, installed like any mod; a profile without it is plain Minecraft.
  Fabric profiles that ran the old built-in client get the mod once on their next launch. Vanilla, Forge and NeoForge
  profiles that ran it are plain Minecraft now (the mod is Fabric-only; 1.8.9 runs it on Legacy Fabric).
- **New instance: Vanilla, Modded, Modpack, Horizon.** Vanilla picks a version. Modded picks a version, a loader
  (Fabric, Forge or NeoForge) and your mods, with the Nether client pinned at the top of the list and the performance
  mods. Modpack installs a Modrinth pack exactly as it ships. The instance list's tabs are All, Vanilla, Modded and
  Horizon, and an instance page no longer has a "Nether client" switch.
- **Terms of Service and Privacy Policy:** the setup and the launcher's first start ask you to accept them
  (nether.clapbxt.com/terms); Settings → Storage & about links them. The Privacy section is gone; its capes and
  Discord switches moved to Settings → Launcher, which now also holds Updates and Beta updates.
- **Home: Jump back in.** The three instances you played most recently (besides the one LAUNCH is set to) sit at the bottom of the banner; click one to make it the launch target, or its play square to start it straight away.
- **Theme styles, not only colours:** four new themes change how the launcher is built. **Liquid Glass** and **Frost** (dark and light glass: see-through panels over a blurred wallpaper, a bright rim on top, capsule pills, rounder corners), **Blocky** (square everything, pixel-font buttons with a deep Minecraft bevel over deepslate tiles) and **Neon** (near-black with a glowing magenta horizon grid, glowing buttons, switches and pills). Custom theme files can use them too with `"style": "glass" | "blocky" | "neon"` and, for glass, their own `"wallpaper"` image.
- Clearer names and one writing style: the side rail reads Home, Instances, Modpacks, Wardrobe (the Modpacks page was titled Install packs); the status bar counts instances, not profiles; Settings' section list, tabs and switches (Skins / Capes, Installed / Browse, Friends / Requests…) use normal capitalisation like the in-game menu.
- **Themes:** Seven built-in themes (Nether Dark, Nether Light, Midnight, OLED, Crimson, Warped, Paper), any accent colour (type a hex code next to the swatches), and Corners (Sharp, Default, Round) in Settings → Personalization. Your own themes are JSON files in the themes folder (Settings → Theme → Themes folder explains the format). The in-game menus, title screen and pause screen follow the launcher's theme, and a theme picked in game comes back to the launcher when the game closes.
- The launcher no longer uses about a fifth of a CPU core while it sits idle on Home: the player preview spins one turn after you move or hover it, and animated capes and cosmetics hold still on Home until then (they keep moving in the Wardrobe).
- Starting a different launcher exe (a new build) while another one is running, for example the installed copy
  hidden in the tray, now asks to close the running one and opens the new one. Before, it silently brought the old
  window back, so a fresh build looked like the old version.
- The close button hides the launcher to the tray by default.
- The Instances page and the new-instance walkthrough now look like the in-game menu: one framed panel with a
  small title, filter pills (All, Vanilla, Modded, Horizon, with counts), instances as cards (wallpaper, icon,
  version and loader, a settings square and a wide Play / Running bar), group sections, and a hint footer. Horizon
  opens as a sheet. The walkthrough has the in-game header, step pills, quieter cards and on / off pills for mods.
- Importing a modpack file or instance folder (picked or dropped on the window) first shows what it is: its
  name (editable), Minecraft version, loader and file count, and how many CurseForge mods won't download.
- Ctrl+1 to Ctrl+4 follow the left rail (Home, Play, Discover, Wardrobe); Ctrl+4 used to open an empty page.
- Install Packs can filter by loader and sort by relevance (the default while you search). A slow search no longer
  replaces the results of a newer one.
- The in-game client now updates by itself. When the launcher starts, it installs a newer client release into all
  your instances, so a client fix no longer needs a launcher update. Each instance keeps its own copy of the client.
- New instance offers four ways to start: Quick, Manual, Modpack (search Modrinth, then Nether on or off) and
  Horizon (added to your list with nothing to set up).
- The Performance mods switch in Manual shows a box for each of its mods: the switch ticks them all, unticking any
  turns it off, and only the ticked ones install.
- Play is one list: modpacks sit with your other instances and Horizon is a row in it, instead of separate tabs.
- Removed the Quick Play strip from the top bar and the Profiles / Friends box from Home; the Home banner now fills
  the page.

### In-game client
- The client has its own version number (1.0.0) and a compatibility number, written into `client.json` by its build.
- Fixed: Minecraft 1.13 could crash when drawing the overlay. The overlay called an OpenGL function through a
  class that LWJGL 3.1.6 doesn't have.

### Development
- The in-game client moved to its own repo, [clapbxt/nether-agent](https://github.com/clapbxt/nether-agent), with its
  full history. This repo is the launcher only. Launcher builds bundle the client release pinned in `client.lock`, or
  a client built next to this repo (`..\nether_agent\build`). See [Building](docs/develop/building.md).
- The in-game client builds with Gradle (`agent\gradlew.bat -p agent build`), with LWJGL and ASM versions pinned.
  You no longer need to launch the game before the first build. `agent\build.ps1` still works and calls Gradle.
- The in-game client's code is split into packages: `platform`, `game`, `framework`, `ui`, `menu`, and one
  `features.*` package per feature.
- The launcher library is being split into crates: `nether-common`, `nether-net`, `nether-auth`, `nether-game` and
  `nether-social` are out of `nether-core`. `nether-core` re-exports them under their old names, so existing imports keep working.
- Windows-only launcher code lives in `nether_common::platform`.
- CI builds the in-game client, tests the launcher libraries on Linux, and type-checks the workspace on Windows on
  every push and pull request.

## 0.4.3 and earlier

See the [GitHub releases](https://github.com/clapbxt/nether-client/releases).
