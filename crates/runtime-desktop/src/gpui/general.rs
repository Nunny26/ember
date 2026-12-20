//! The Ember and About tabs: Ember's own switches, then its version and the
//! Discord it runs on.

use std::sync::{
   Arc,
   OnceLock,
};

use super::{
   Action,
   BtnSize,
   BtnVariant,
   Builder,
   RawDiv,
};
#[cfg(any(windows, target_os = "linux"))]
use std::sync::PoisonError;
#[cfg(any(windows, target_os = "linux"))]
use super::{
   DiscordStep,
   SELECT_FN_VTBL,
   UI_STATE,
   fraction,
   native_select,
   register_action,
};

pub(super) fn render_tab(b: &Builder, mut root: RawDiv) -> RawDiv {
   if let Some(health) = patch_health(b) {
      root = heading(b, root, "Patch health");
      root = b.push_div(root, health);
   }
   root = heading(b, root, "Developer");
   root = b.push_div(root, developer_card(b));
   root = heading(b, root, "Startup");
   root = b.push_div(root, startup_card(b));
   root
}

/// The About tab: which Ember this is, then the Discord it runs on.
pub(super) fn about_tab(b: &Builder, mut root: RawDiv) -> RawDiv {
   root = heading(b, root, "Version");
   root = b.push_div(root, ember_card(b));
   root = heading(b, root, "Running on");
   root = b.push_div(root, discord_card(b));
   root
}

/// A heading above a group, in Discord's settings style.
fn heading(b: &Builder, mut root: RawDiv, title: &str) -> RawDiv {
   if let Some(label) = super::page::section_title(b, title) {
      root = b.push_div(root, label);
   }
   root
}

/// What this Discord build lacks, as a callout: one summary line that opens
/// to the features as tags. `None` when everything works.
fn patch_health(b: &Builder) -> Option<RawDiv> {
   const ALIGN_CENTER: u8 = 4;
   const FLEX_WRAP: u8 = 1;
   let failed = crate::health::snapshot().feature_failures();
   if failed.is_empty() {
      return None;
   }
   let open = UI_STATE_OPEN.load(std::sync::atomic::Ordering::Relaxed);
   let build = crate::discord_version::installed()
      .map_or_else(|| "this Discord build".to_owned(), |build| format!("Discord {build}"));
   let plural = if failed.len() == 1 { "feature" } else { "features" };
   let summary = format!("{} {plural} off on {build}", failed.len());

   let mut group = b.card(12.0, 16.0, 8.0, 0.0);
   let mut head = b.h_row(12.0, true);
   b.style_div(&mut head, |s| s.set(s.at.align_items, ALIGN_CENTER));
   let title = b.text_line_weighted(&summary, b.theme.text, 15.0, Some(600.0))?;
   head = b.push_div(head, title);
   let toggle = if open { "Hide \u{25B4}" } else { "Show \u{25BE}" };
   if let Some(label) = b.text_line_weighted(toggle, b.theme.muted, 13.0, Some(600.0)) {
      head = b.push_div(head, label);
   }
   #[cfg(all(windows, x86_desktop))]
   super::hover_background(&mut head, "ember-patch-health", b.theme.hover);
   b.style_div(&mut head, |s| {
      s.lengths(&s.at.padding, super::gpui_px(6.0));
      s.lengths(&s.at.corner_radii, super::gpui_px(super::chrome::SMALL_RADIUS));
   });
   group = b.push_div(group, b.clickable(head, Action::TogglePatchHealth));
   if open {
      // In line with the summary, which sits in its hover padding.
      let mut body = b.v_stack(12.0);
      b.style_div(&mut body, |s| {
         s.length(s.at.padding[1], super::gpui_px(6.0));
         s.length(s.at.padding[3], super::gpui_px(6.0));
      });
      if let Some(note) = b.text_line(
         "Everything else in Ember works. These come back once Ember supports this build.",
         b.theme.muted,
         13.0,
      ) {
         body = b.push_div(body, note);
      }
      let mut tags = b.h_row(6.0, false);
      b.style_div(&mut tags, |s| {
         s.set(s.at.flex_wrap, FLEX_WRAP);
         s.lengths(&s.at.gap, super::gpui_px(6.0));
      });
      for patch in &failed {
         if let Some(tag) = b.chip(&feature_label(patch.name), b.theme.text, 0.08) {
            tags = b.push_div(tags, tag);
         }
      }
      body = b.push_div(body, tags);
      group = b.push_div(group, body);
   }
   Some(group)
}

/// Whether the Patch health callout is open.
pub(super) static UI_STATE_OPEN: std::sync::atomic::AtomicBool =
   std::sync::atomic::AtomicBool::new(false);

/// Discord's staff switches, Ember's developer mode, and the runtime
/// controls.
fn developer_card(b: &Builder) -> RawDiv {
   let mut dev_card = b.card(12.0, 16.0, 8.0, 0.20);
   dev_card = b.push_div(
      dev_card,
      b.switch_row(
         "sunbird-staff-unlock",
         "Staff Unlock",
         Some("Discord's staff-only settings, experiments and developer menus."),
         phoenix_runtime::staff_enabled(),
         Action::ToggleStaff,
      ),
   );
   dev_card = b.push_div(dev_card, b.divider());
   dev_card = b.push_div(
      dev_card,
      b.switch_row(
         "sunbird-developer-mode",
         "Developer Mode",
         Some("Install any Discord build from Discord's manifests. Other builds can break Ember."),
         crate::config::load().developer_mode,
         Action::ToggleDeveloperMode,
      ),
   );
   dev_card = b.push_div(dev_card, b.divider());
   dev_card = b.push_div(
      dev_card,
      b.action_row(
         "sunbird-open-devtools",
         "Runtime Console & DevTools",
         &format!("Live logs and a JavaScript console. {}", phoenix_ui_desktop::DEVTOOLS_SHORTCUT),
         "Open DevTools",
         BtnVariant::Secondary,
         BtnSize::Medium,
         Action::OpenDevTools,
      ),
   );
   dev_card = b.push_div(dev_card, b.divider());
   let (desc, button, action) = if crate::safe_mode::reason().is_some() {
      (
         "Plugins are off for this start. Restart to load them again.",
         "Restart Normally",
         Action::RestartSunbird,
      )
   } else {
      (
         "Start once with every plugin off, to find one that crashes Discord.",
         "Restart Without Plugins",
         Action::RestartWithoutPlugins,
      )
   };
   dev_card = b.push_div(
      dev_card,
      b.action_row(
         "sunbird-safe-mode",
         "Safe Mode",
         desc,
         button,
         BtnVariant::Secondary,
         BtnSize::Medium,
         action,
      ),
   );
   dev_card
}

/// How the launcher starts Ember (`launcher.conf`), and what failed to hook.
fn startup_card(b: &Builder) -> RawDiv {
   let config = crate::config::load();
   let mut start_card = b.card(12.0, 16.0, 8.0, 0.20);
   start_card = b.push_div(
      start_card,
      b.switch_row(
         "sunbird-auto-start",
         "Start Ember on login",
         None,
         config.auto_start,
         Action::SetStartupSetting(|config, on| config.auto_start = on),
      ),
   );
   #[cfg(windows)]
   {
      start_card = b.push_div(start_card, b.divider());
      start_card = b.push_div(
         start_card,
         b.switch_row(
            "sunbird-start-minimized",
            "Start minimized on login",
            Some("Opens in the system tray."),
            config.start_minimized,
            Action::SetStartupSetting(|config, on| config.start_minimized = on),
         ),
      );
   }
   start_card
}

/// What a patch the health check names does, in words for the Patch Health
/// row rather than the module names the log uses.
fn feature_label(name: &str) -> String {
   match name {
      "restart" => "restart redirect",
      "context_menu" => "extra menu items",
      "completions" => "plugin autocomplete",
      "double_click" => "double-click actions",
      "user_settings" => "direct settings writes",
      "builtin_commands" => "plugin slash commands",
      "profile_roles" => "expanded profile roles",
      "members" => "DM list extras",
      "profiles" => "profile extras",
      "server_list" => "folder auto-toggle",
      "favorite_media" => "favorite media",
      "gif_picker" => "GIF picker tweaks",
      "toolbar" => "header buttons",
      "mana_theme" => "theme colors",
      "element_rules" => "element rules",
      "ready" => "startup hooks",
      "pending_delete" => "instant delete",
      other => return other.replace('_', " "),
   }
   .to_owned()
}

/// Ember's version and where it comes from.
fn ember_card(b: &Builder) -> RawDiv {
   let mut card = b.card(10.0, 16.0, 8.0, 0.20);
   let (label, variant, action) = match crate::ember_update::state() {
      crate::ember_update::State::Ready { .. } => {
         ("Restart to Update", BtnVariant::Primary, Action::RestartToUpdate)
      },
      _ => ("Check for Updates", BtnVariant::Secondary, Action::CheckEmberUpdate),
   };
   card = b.push_div(
      card,
      b.action_row(
         "ember-update",
         &format!("Ember {}", crate::ember_update::VERSION),
         &crate::ember_update::describe(),
         label,
         variant,
         BtnSize::Medium,
         action,
      ),
   );
   card = b.push_div(card, b.divider());
   card = b.push_div(
      card,
      b.text_block(
         "About Ember",
         &format!(
            "A client mod for Discord Phoenix, built on the open-source Sunbird engine \
             (EUPL-1.2). Updates come from github.com/{}.",
            crate::ember_update::REPO
         ),
      ),
   );
   card
}

/// The Discord Ember runs on, and Discord's own build tools in Developer Mode.
fn discord_card(b: &Builder) -> RawDiv {
   let mut card = b.card(10.0, 16.0, 8.0, 0.20);
   #[cfg(any(windows, target_os = "linux"))]
   {
      card = b.push_div(card, discord_row(b));
      if crate::config::load().developer_mode {
         card = b.push_div(b.push_div(card, b.divider()), discord_manifest_row(b));
      }
   }
   #[cfg(target_os = "macos")]
   if let Some(row) = discord_info_row(b) {
      card = b.push_div(card, row);
   }
   card
}

/// Asks for explicit confirmation before enabling Ember Developer Mode.
pub(super) fn confirm_developer_mode() {
   use crate::modal::{
      ModalButton,
      ModalSection,
      PageModalSpec,
   };

   let page_id = Arc::new(OnceLock::<u64>::new());
   let close_id = Arc::clone(&page_id);
   let id = crate::modal::open_page(PageModalSpec {
      title:    "Enable Ember Developer Mode?".to_owned(),
      sections: vec![
         ModalSection::Text {
            title: Some("For testing builds".to_owned()),
            text:  "Developer Mode unlocks tools such as installing unverified or older \
                    Discord builds from manifests. Builds installed this way can break Ember \
                    patches or crash Discord."
               .to_owned(),
         },
         ModalSection::Footer(vec![ModalButton {
            label:    "Enable Developer Mode".to_owned(),
            icon:     None,
            size:     None,
            danger:   true,
            primary:  false,
            on_press: Arc::new(move || {
               if let Some(&id) = close_id.get() {
                  crate::modal::close_page(id);
               }
               crate::config::update(|config| config.developer_mode = true);
               std::thread::spawn(crate::config::save_or_report);
               log::warn!("sunbird developer mode enabled");
               crate::settings::refresh();
            }),
         }]),
      ],
      frames:   Vec::new(),
   });
   let _ = page_id.set(id);
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn run_discord_step(step: DiscordStep) {
   use crate::discord_update as discord;
   match step {
      DiscordStep::Check => discord::check(),
      DiscordStep::Download => discord::download(),
      DiscordStep::Cancel => discord::cancel(),
      DiscordStep::Restart => discord::restart(),
      DiscordStep::RefreshManifests => discord::refresh_manifests(),
      DiscordStep::SelectManifest(index) => {
         UI_STATE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .manifest_open = false;
         discord::select_manifest(index);
      },
      DiscordStep::ToggleManifestMenu => {
         let mut ui = UI_STATE.lock().unwrap_or_else(PoisonError::into_inner);
         ui.manifest_open = !ui.manifest_open;
         drop(ui);
         crate::settings::refresh();
      },
      DiscordStep::InstallSelected => discord::install_selected_manifest(),
      DiscordStep::CustomManifest => open_custom_manifest_prompt(),
   }
}

/// Developer-mode inline select and controls to install any Discord
/// build from live manifests or a custom channel/version.
#[cfg(any(windows, target_os = "linux"))]
fn discord_manifest_row(b: &Builder) -> RawDiv {
   use crate::discord_update::{
      self as discord,
      ManifestState,
   };

   let state = discord::manifests();
   if matches!(state, ManifestState::Unchecked) {
      discord::refresh_manifests();
   }
   let busy = discord::busy();
   let mut stack = b.v_stack(10.0);

   match state {
      ManifestState::Unchecked | ManifestState::Loading => {
         b.push_div(
            stack,
            b.action_row(
               "sunbird-discord-manifest-loading",
               "Discord Manifest Builds",
               "Fetching live Discord manifests (canary, development, ptb, stable) and Ember's \
                pinned build...",
               "Loading...",
               BtnVariant::Secondary,
               BtnSize::Medium,
               Action::DiscordUpdate(DiscordStep::RefreshManifests),
            ),
         )
      },
      ManifestState::Loaded { catalog, selected } => {
         let desc = "Developer Mode: select any Discord build from live manifests (including \
                     downgrades and channel switches) or enter a custom channel and version.";
         stack = b.push_div(stack, b.text_block("Discord Manifest Builds", desc));
         let actions = discord_manifest_actions(b, !catalog.entries.is_empty(), busy);
         if catalog.entries.is_empty() {
            return b.push_div(stack, actions);
         }
         discord_manifest_picker(b, stack, &catalog.entries, selected, actions)
      },
   }
}

#[cfg(any(windows, target_os = "linux"))]
fn discord_manifest_actions(b: &Builder, has_entries: bool, busy: bool) -> RawDiv {
   let mut actions = b.h_row(8.0, true);
   if has_entries {
      let install_label = if busy { "Working..." } else { "Install" };
      actions = b.push_button(
         actions,
         "sunbird-discord-manifest-install",
         install_label,
         BtnVariant::Primary,
         BtnSize::Medium,
         Action::DiscordUpdate(DiscordStep::InstallSelected),
      );
   }
   actions = b.push_button(
      actions,
      "sunbird-discord-manifest-custom",
      "Custom...",
      BtnVariant::Secondary,
      BtnSize::Medium,
      Action::DiscordUpdate(DiscordStep::CustomManifest),
   );
   b.push_button(
      actions,
      "sunbird-discord-manifest-refresh",
      "Refresh",
      BtnVariant::Secondary,
      BtnSize::Medium,
      Action::DiscordUpdate(DiscordStep::RefreshManifests),
   )
}

#[cfg(any(windows, target_os = "linux"))]
fn discord_manifest_picker(
   b: &Builder,
   mut stack: RawDiv,
   entries: &[crate::discord_update::ManifestEntry],
   selected: usize,
   actions: RawDiv,
) -> RawDiv {
   let chosen = selected.min(entries.len().saturating_sub(1));
   let names: Vec<&str> = entries.iter().map(|entry| entry.label.as_str()).collect();
   let choose = register_action(Action::Choose(
      (0..entries.len())
         .map(|idx| Action::DiscordUpdate(DiscordStep::SelectManifest(idx)))
         .collect(),
   ));

   let mut controls = b.h_row(12.0, true);
   if b.sym.div_push_any.is_some()
      && let Some(mut select) = native_select(
         "sunbird-discord-manifest-select",
         &names,
         Some(chosen),
         &raw const SELECT_FN_VTBL,
         choose,
      )
   {
      let mut wrap = b.raw_div();
      b.style_div(&mut wrap, |s| s.length(s.at.size[0], fraction(0.55)));
      if b.push_any(&mut wrap, &mut select) {
         controls = b.push_div(controls, wrap);
         controls = b.push_div(controls, actions);
         return b.push_div(stack, controls);
      }
   }

   let open = UI_STATE
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .manifest_open;
   let labels: Vec<(&str, bool)> = names
      .iter()
      .enumerate()
      .map(|(idx, &label)| (label, idx == chosen))
      .collect();
   let current_label = names.get(chosen).copied().unwrap_or("Select build");
   let (picker, menu) = b.dropdown(current_label, open, &labels, false, |div, at| {
      let action = at.map_or(
         Action::DiscordUpdate(DiscordStep::ToggleManifestMenu),
         |idx| Action::DiscordUpdate(DiscordStep::SelectManifest(idx)),
      );
      b.clickable(div, action)
   });
   controls = b.push_div(controls, picker);
   controls = b.push_div(controls, actions);
   stack = b.push_div(stack, controls);
   if let Some(menu) = menu {
      stack = b.push_div(stack, menu);
   }
   stack
}

#[cfg(any(windows, target_os = "linux"))]
fn open_custom_manifest_prompt() {
   use crate::modal::Prompt;

   if crate::discord_update::busy() {
      phoenix_ui_desktop::toast("A Discord download is already in progress.");
      return;
   }
   let known = crate::discord_update::known_manifests();
   crate::modal::open_prompt(Prompt {
      title:     "Channel & version (e.g. canary 2.0.100809 or development 2.0.1)".to_owned(),
      on_submit: Arc::new(move |text| {
         match crate::discord_update::parse_custom_manifest(&text, &known) {
            Ok(entry) => crate::discord_update::install_manifest(entry),
            Err(err) => phoenix_ui_desktop::toast(&err),
         }
      }),
   });
}

/// Discord's own update: the pinned build, downloaded only on a press, with
/// a bar while it downloads.
#[cfg(any(windows, target_os = "linux"))]
fn discord_row(b: &Builder) -> RawDiv {
   use crate::discord_update::{
      self as discord,
      State,
   };
   let state = discord::state();
   if matches!(state, State::Unchecked) {
      discord::check();
   }
   // Discord's own install, or a build already current: a plain line, since
   // the only button would re-read Sunbird's tested-build list.
   #[cfg(windows)]
   if matches!(state, State::ChannelInstall | State::Current) {
      return plain_discord_row(b, matches!(state, State::ChannelInstall));
   }
   let (line, fraction) = discord::describe(&state);
   let (label, variant, step) = match state {
      State::Unchecked | State::Checking => {
         ("Checking...", BtnVariant::Secondary, DiscordStep::Check)
      },
      State::Current => ("Check Again", BtnVariant::Secondary, DiscordStep::Check),
      #[cfg(target_os = "linux")]
      State::Unmanaged => ("Check Again", BtnVariant::Secondary, DiscordStep::Check),
      #[cfg(windows)]
      State::ChannelInstall => ("Check Again", BtnVariant::Secondary, DiscordStep::Check),
      State::Available(_) => ("Download", BtnVariant::Primary, DiscordStep::Download),
      State::Downloading { .. } => ("Cancel", BtnVariant::Secondary, DiscordStep::Cancel),
      State::Unpacking(_) => ("Working...", BtnVariant::Secondary, DiscordStep::Check),
      State::Ready(_) => ("Restart Discord", BtnVariant::Primary, DiscordStep::Restart),
      State::Failed(_) => ("Try Again", BtnVariant::Secondary, DiscordStep::Check),
   };
   let row = b.action_row(
      "sunbird-discord-update",
      "Discord",
      &line,
      label,
      variant,
      BtnSize::Medium,
      Action::DiscordUpdate(step),
   );
   let Some(fraction) = fraction else {
      return row;
   };
   let mut stack = b.v_stack(8.0);
   stack = b.push_div(stack, row);
   b.push_div(stack, b.progress_bar(fraction))
}

/// The running Discord, who keeps it current, and how much of Ember this
/// build supports.
#[cfg(windows)]
fn plain_discord_row(b: &Builder, channel: bool) -> RawDiv {
   let version = crate::discord_version::installed().unwrap_or_else(|| "this build".to_owned());
   let off = crate::health::snapshot().feature_failures().len();
   let support = match off {
      0 => "Every Ember feature works on it.".to_owned(),
      1 => "One Ember feature is off on it, listed under Patch Health on the Ember page."
         .to_owned(),
      n => format!("{n} Ember features are off on it, listed under Patch Health on the Ember page."),
   };
   let updater = if channel {
      "Discord's own updater keeps this install current."
   } else {
      "This is a separate Discord install that Ember started directly."
   };
   b.text_block(&format!("Discord {version}"), &format!("{updater} {support}"))
}

/// The installed Discord and the builds Ember is tested with. Discord's
/// own updater keeps it current on macOS, so there is nothing to download.
#[cfg(target_os = "macos")]
fn discord_info_row(b: &Builder) -> Option<RawDiv> {
   static FETCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

   let Some(pins) = crate::discord_pins::last() else {
      if !FETCHING.swap(true, std::sync::atomic::Ordering::Relaxed) {
         std::thread::spawn(|| {
            if crate::discord_pins::fetch().is_ok() {
               crate::settings::refresh();
            }
         });
      }
      return None;
   };
   let line = pins.summary(crate::discord_version::installed().as_deref());
   (!line.is_empty()).then(|| b.text_block("Discord", &line))
}

