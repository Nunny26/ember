# Ember

A client mod for Discord Phoenix, Discord's native Rust client, on Windows.

Ember is a fork of [Sunbird](https://github.com/sunbird-tools/sunbird) with its
own launcher behaviour, settings design and plugin set:

- **One Discord.** Discord's own shortcuts and taskbar pin open Ember, and the
  window keeps Discord's taskbar identity, so there is never a second,
  unmodded Discord window.
- **Updates itself.** Ember checks this repository's releases a little after
  Discord starts, downloads a newer version in the background, verifies it, and
  offers a restart. User Settings -> Ember -> About shows the state and has a
  Check for Updates button.
- **Plugins** for chat and servers, including Game Activity Toggle (hide your
  game activity, with a button beside Mute), View Raw, Fix Embeds, Read All,
  Better Folders, Member Count and more, all managed in User Settings -> Ember.

## Install

Download `ember-dist.zip` from the
[latest release](https://github.com/Nunny26/ember/releases/latest), extract it,
and run in PowerShell from that folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-ember.ps1
```

It needs Discord Stable with Phoenix turned on. The script asks before it
closes Discord. After that, updates arrive inside Discord.

## Building

Ember builds like Sunbird (see [AGENTS.md](AGENTS.md)), with LLVM on `PATH`:

```powershell
cargo build --release -p phoenix-inject -p phoenix-loader
```

`phoenix-inject.exe` is the launcher (`ember.exe`) and `phoenix.dll` the mod.
`scripts/publish-release.ps1` publishes a release that installs update to;
raise `VERSION` in `crates/runtime-desktop/src/ember_update.rs` first.

## License

[EUPL-1.2](LICENSE), as Sunbird. Client mods break Discord's Terms of Service;
use Ember at your own risk.
