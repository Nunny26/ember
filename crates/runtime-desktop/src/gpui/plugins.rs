//! The Plugins tab: one toolbar for search, install and bulk actions, then an
//! equal-height card grid.

use phoenix_runtime::PluginInfo;

use super::{
   Action,
   Builder,
   DesktopCompat,
   PluginFilter,
   RawDiv,
   UiState,
   fraction,
   gpui_px,
   matches_query,
};

/// Settings' gear, for a card whose plugin or theme has settings.
pub(super) const GEAR_SVG: &str =
   "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path fill-rule=\"evenodd\" \
    d=\"M19.90 9.81 L22.64 10.17 L22.64 13.83 L19.90 14.19 L19.13 16.04 L20.82 18.23 L18.23 20.82 \
    L16.04 19.13 L14.19 19.90 L13.83 22.64 L10.17 22.64 L9.81 19.90 L7.96 19.13 L5.77 20.82 L3.18 \
    18.23 L4.87 16.04 L4.10 14.19 L1.36 13.83 L1.36 10.17 L4.10 9.81 L4.87 7.96 L3.18 5.77 L5.77 \
    3.18 L7.96 4.87 L9.81 4.10 L10.17 1.36 L13.83 1.36 L14.19 4.10 L16.04 4.87 L18.23 3.18 L20.82 \
    5.77 L19.13 7.96Z M12 8.6 A3.4 3.4 0 1 0 12 15.4 A3.4 3.4 0 1 0 12 8.6Z\"/></svg>";

/// An `i` in a ring, for a card whose plugin has only details.
const INFO_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path \
                        fill-rule=\"evenodd\" d=\"M12 2 A10 10 0 1 0 12 22 A10 10 0 1 0 12 2Z M12 \
                        3.8 A8.2 8.2 0 1 1 12 20.2 A8.2 8.2 0 1 1 12 3.8Z M10.9 10.5 H13.1 V17 \
                        H10.9Z M12 6.4 A1.35 1.35 0 1 0 12 9.1 A1.35 1.35 0 1 0 12 6.4Z\"/></svg>";

/// The filters, the install buttons and the bulk controls, then the plugin
/// grid.
pub(super) fn render_tab(
   b: &Builder,
   root: RawDiv,
   plugins: &[PluginInfo],
   ui: &UiState,
   search: Option<crate::modal::PageField>,
) -> RawDiv {
   const FILTERS: [PluginFilter; 3] = [
      PluginFilter::All,
      PluginFilter::Enabled,
      PluginFilter::Disabled,
   ];
   let dropdown = super::page::Dropdown {
      label:   ui.filter.label(),
      open:    ui.filter_open,
      toggle:  Action::ToggleFilterMenu,
      options: FILTERS
         .into_iter()
         .map(|filter| {
            (
               filter.label(),
               filter == ui.filter,
               Action::SetFilter(filter),
            )
         })
         .collect(),
   };
   let (root, query) = super::page::toolbar(b, root, search, &dropdown, toolbar_actions(b));

   let cards = plugins
      .iter()
      .filter(|plugin| {
         ui.filter.keeps(plugin)
            && matches_query(&plugin.name, plugin.header.description.as_deref(), &query)
      })
      .map(|plugin| card(b, plugin))
      .collect();
   let empty = if plugins.is_empty() {
      "Open Plugin Catalog to install plugins."
   } else {
      "No plugins match the current filters."
   };
   b.push_div(root, grid(b, "Plugins", cards, empty, Some(bulk_links(b))))
}

/// Enable All and Disable All as quiet pills beside the section heading.
fn bulk_links(b: &Builder) -> RawDiv {
   let mut links = b.h_row(6.0, false);
   for (label, on) in [("Enable all", true), ("Disable all", false)] {
      if let Some(mut pill) = b.text_line_weighted(label, b.theme.muted, 12.0, Some(600.0)) {
         b.style_div(&mut pill, |s| {
            s.pad_xy(10.0, 3.0);
            s.lengths(&s.at.corner_radii, gpui_px(super::chrome::PILL));
            s.solid_background(b.theme.surface);
         });
         #[cfg(all(windows, x86_desktop))]
         super::hover_background(&mut pill, &format!("ember-bulk-{on}"), b.theme.hover);
         links = b.push_div(links, b.clickable(pill, Action::SetAllPlugins(on)));
      }
   }
   links
}

/// Shows Ember's plugins folder in the file manager. The opener waits for
/// its child, so it runs off Discord's UI thread.
pub(super) fn open_folder() {
   let Some(dir) = phoenix_runtime::state().map(phoenix_runtime::State::plugins_dir) else {
      return;
   };
   std::thread::spawn(move || crate::gpui_theme::open_dir(&dir));
}

/// Copies the plugin list to the clipboard, as there is no save dialog to
/// write it with.
pub(super) fn export_list() {
   let copied = phoenix_runtime::plugin_list::export()
      .map_err(|err| err.to_string())
      .and_then(|json| phoenix_ui_desktop::copy(&json).map_err(|err| err.to_string()));
   match copied {
      Ok(()) => {
         phoenix_ui_desktop::toast(&format!(
            "Copied your plugin list, paste it into {} to share it",
            phoenix_runtime::plugin_list::FILE_NAME
         ));
      },
      Err(err) => {
         log::warn!("sunbird settings: export plugin list: {err}");
         phoenix_ui_desktop::toast(&format!("Export failed: {err}"));
      },
   }
}

/// Applies a plugin list the user picks. The picker and the import's dialog
/// both wait, so it runs off Discord's UI thread.
pub(super) fn import_list() {
   let Some(path) = phoenix_ui_desktop::pick_path(&phoenix_ui_desktop::Pick::PLUGIN_LIST) else {
      return;
   };
   let imported = std::fs::read(&path)
      .map_err(|err| err.to_string())
      .and_then(|bytes| {
         phoenix_runtime::plugin_list::import(&bytes).map_err(|err| err.to_string())
      });
   match imported {
      Ok(Some(done)) => {
         log::info!("sunbird settings: {done}");
         phoenix_ui_desktop::toast(&done.to_string());
         crate::settings::refresh();
      },
      Ok(None) => {},
      Err(err) => {
         log::warn!("sunbird settings: import plugin list: {err}");
         phoenix_ui_desktop::toast(&format!("Import failed: {err}"));
      },
   }
}

/// Icon buttons beside the filter: install, the folder and plugin lists.
fn toolbar_actions(b: &Builder) -> RawDiv {
   let tools = [
      ("LinkPlus", "Install from URL", Action::OpenInstallUrl),
      ("FileUp", "Install from File", Action::InstallFromFile),
      ("Folder", "Open Plugins Folder", Action::OpenPluginsFolder),
      ("Download", "Import Plugin List", Action::ImportPlugins),
      ("Upload", "Export Plugin List", Action::ExportPlugins),
   ];
   let mut actions = b.h_row(2.0, false);
   for (icon, label, action) in tools {
      let id = format!("sunbird-tool-{icon}");
      if let Some(mut tool) = b.tool_button(&id, icon, label, b.theme.muted, action) {
         b.push_any(&mut actions, &mut tool);
      }
   }
   actions
}

/// HSLA red for a plugin whose patch this Discord build lacks.
const BROKEN: [f32; 4] = [0.0, 0.85, 0.68, 1.0];

/// A plugin's card: its name, description and desktop support on the left,
/// the gear or info icon and its switch on the right.
fn card(b: &Builder, plugin: &PluginInfo) -> RawDiv {
   let mut desc = plugin.header.description.clone().unwrap_or_default();
   // The modal shows the whole error; a stack trace would stretch the card.
   if let Some(err) = plugin.state.error().and_then(|err| err.lines().next()) {
      if !desc.is_empty() {
         desc.push_str(" · ");
      }
      desc.push_str("Error: ");
      desc.push_str(err);
   }
   let broken = plugin.state.is_on() && !crate::holds::missing(&plugin.name).is_empty();
   let badge = if broken {
      b.chip("Broken on this Discord build", BROKEN, 0.14)
   } else {
      b.compat_badge(DesktopCompat::of(&plugin.name, &plugin.header.platform))
   };
   let text = card_text(b, &display_name(&plugin.name), &desc, badge);

   let mut controls = b.h_row(8.0, false);
   let (svg, fallback, label) = if plugin.settings.is_empty() {
      (INFO_SVG, "i", "Info")
   } else {
      (GEAR_SVG, "\u{2699}", "Settings")
   };
   if let Some(mut icon) = b.icon_button(
      &format!("sunbird-plugin-open-{}", plugin.name),
      svg,
      fallback,
      label,
      Action::OpenPlugin(plugin.name.clone()),
   ) {
      b.push_any(&mut controls, &mut icon);
   }
   // A plugin this platform cannot run has nothing to switch.
   if plugin.state.supported() {
      controls = b.push_div(
         controls,
         tight_switch(
            b,
            b.switch_row(
               &format!("sunbird-plugin-{}", plugin.name),
               "",
               None,
               plugin.state.is_on(),
               Action::TogglePlugin(plugin.name.clone()),
            ),
         ),
      );
   }
   frame_lit(b, text, controls, plugin.state.is_on())
}

/// `game-activity-toggle` as `Game Activity Toggle`, for card titles. Search
/// and settings keep the plugin's own name.
pub(super) fn display_name(name: &str) -> String {
   // Names that are one word, or a brand, in their own spelling.
   match name {
      "fakenitro" => return "Fake Nitro".to_owned(),
      "dearrow" => return "DeArrow".to_owned(),
      "taptap" => return "TapTap".to_owned(),
      _ => {},
   }
   name
      .split(['-', '_'])
      .filter(|word| !word.is_empty())
      .map(|word| match word {
         "nsfw" | "gif" | "dm" | "url" | "id" | "ui" => word.to_uppercase(),
         "gifs" | "dms" | "urls" | "ids" => {
            let (head, tail) = word.split_at(word.len() - 1);
            format!("{}{tail}", head.to_uppercase())
         },
         _ => {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
               first.to_uppercase().chain(chars).collect::<String>()
            })
         },
      })
      .collect::<Vec<_>>()
      .join(" ")
}

/// A card's name, description and any `badge`, which [`frame`] lays out.
pub(super) struct CardText {
   name:  String,
   desc:  String,
   badge: Option<RawDiv>,
}

/// Packs a card's text for [`frame`].
pub(super) fn card_text(_b: &Builder, name: &str, desc: &str, badge: Option<RawDiv>) -> CardText {
   CardText {
      name: name.to_owned(),
      desc: desc.to_owned(),
      badge,
   }
}

/// `title` and its count, with any `end` at the far side, over `cards`, two to
/// a row and as tall as the tallest in their row, or `empty` when there are
/// none.
pub(super) fn grid(
   b: &Builder,
   title: &str,
   cards: Vec<RawDiv>,
   empty: &str,
   end: Option<RawDiv>,
) -> RawDiv {
   const ALIGN_STRETCH: u8 = 6;
   let mut body = b.v_stack(8.0);
   let mut head = b.h_row(12.0, true);
   if let Some(label) = super::page::section_title(b, &format!("{title} \u{2014} {}", cards.len())) {
      head = b.push_div(head, label);
   }
   if let Some(end) = end {
      head = b.push_div(head, end);
   }
   body = b.push_div(body, head);
   if cards.is_empty() {
      let mut message = b.card(8.0, 16.0, 8.0, 0.18);
      message = b.push_div(message, b.text_block("Nothing here", empty));
      return b.push_div(body, message);
   }
   let mut rows = b.v_stack(8.0);
   let mut cards = cards.into_iter();
   while let Some(first) = cards.next() {
      let mut row = b.h_row(8.0, false);
      b.style_div(&mut row, |s| s.set(s.at.align_items, ALIGN_STRETCH));
      row = b.push_div(row, first);
      if let Some(second) = cards.next() {
         row = b.push_div(row, second);
      } else {
         // An empty half keeps a lone last card as wide as the others.
         let mut spacer = b.raw_div();
         b.style_div(&mut spacer, |s| {
            s.length(s.at.size[0], fraction(0.5));
            // Shrinks with the card by half the gap each, as a full row does.
            s.float(s.at.flex_shrink, 1.0);
         });
         row = b.push_div(row, spacer);
      }
      rows = b.push_div(rows, row);
   }
   b.push_div(body, rows)
}

/// A half-width card: the name and `controls` on one row, the description
/// and any badge under them. Flat, like Discord's own setting tiles, with a
/// lighter surface under the pointer.
pub(super) fn frame(b: &Builder, text: CardText, controls: RawDiv) -> RawDiv {
   const ALIGN_CENTER: u8 = 4;
   let CardText { name, desc, badge } = text;
   let mut card = b.v_stack(6.0);
   b.style_div(&mut card, |s| {
      s.lengths(&s.at.corner_radii, gpui_px(super::chrome::CARD_RADIUS));
      s.pad_xy(16.0, 14.0);
      s.solid_background(b.theme.surface);
      s.length(s.at.size[0], fraction(0.5));
      // Flex items keep their content's width unless allowed below it, which
      // pushed the pair past the page and the text past the controls.
      s.length(s.at.min_size[0], gpui_px(0.0));
   });
   #[cfg(all(windows, x86_desktop))]
   super::hover_background(&mut card, &format!("ember-tile-{name}"), b.theme.hover);

   let mut top = b.h_row(12.0, true);
   b.style_div(&mut top, |s| s.set(s.at.align_items, ALIGN_CENTER));
   // The styled lines need optional symbols; a build without them still names
   // the card and shows its description through the required text block.
   let title = b.text_line_weighted(&name, b.theme.text, 15.0, Some(600.0));
   let line = (!desc.is_empty())
      .then(|| b.text_line(&desc, b.theme.muted, 13.0))
      .flatten();
   let styled = title.is_some() && (desc.is_empty() || line.is_some());
   let mut left = match title {
      Some(title) if styled => title,
      _ => b.text_block(&name, &desc),
   };
   b.style_div(&mut left, |s| {
      s.length(s.at.min_size[0], gpui_px(0.0));
      s.float(s.at.flex_shrink, 1.0);
   });
   top = b.push_div(top, left);
   let mut controls = controls;
   b.style_div(&mut controls, |s| s.float(s.at.flex_shrink, 0.0));
   top = b.push_div(top, controls);
   card = b.push_div(card, top);
   if styled && let Some(line) = line {
      card = b.push_div(card, line);
   }
   if let Some(badge) = badge {
      let mut wrap = b.h_row(6.0, false);
      b.style_div(&mut wrap, |s| s.length(s.at.padding[0], gpui_px(4.0)));
      card = b.push_div(card, b.push_div(wrap, badge));
   }
   card
}

/// A card's switch without the row padding Discord's switch row brings, which
/// would push the description away from the title.
pub(super) fn tight_switch(b: &Builder, mut switch: RawDiv) -> RawDiv {
   b.style_div(&mut switch, |s| {
      s.length(s.at.margin[0], gpui_px(-5.0));
      s.length(s.at.margin[2], gpui_px(-5.0));
   });
   switch
}

/// [`frame`] for a card that can be on. Whether it is shows in its switch.
pub(super) fn frame_lit(b: &Builder, text: CardText, controls: RawDiv, _lit: bool) -> RawDiv {
   frame(b, text, controls)
}
