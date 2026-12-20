//! The Ember page shell: the content column, the hero card, the tab bar,
//! and the toolbar shared by the plugins and catalog tabs.

use std::{
   collections::HashSet,
   ffi::c_void,
};

use phoenix_runtime::PluginInfo;

use super::{
   Action,
   BtnSize,
   BtnVariant,
   Builder,
   RawAnyElement,
   RawDiv,
   SELECT_FN_VTBL,
   Tab,
   UiState,
   W_FULL,
   catalog,
   chrome,
   chrome::Theme,
   general,
   gpui_px,
   native_select,
   plugins,
   register_action,
   themes,
};
use crate::modal::PageField;

/// Draws the whole page into `sret`, centred in Discord's settings pane.
pub(super) fn render(
   b: &Builder,
   ui: &UiState,
   all: &[PluginInfo],
   sret: *mut RawAnyElement,
   window: *mut c_void,
   app: *mut c_void,
) {
   const ALIGN_CENTER: u8 = 4;
   let mut page = b.v_stack(0.0);
   b.style_div(&mut page, |s| {
      s.length(s.at.size[0], W_FULL);
      s.set(s.at.align_items, ALIGN_CENTER);
   });
   let mut column = b.v_stack(14.0);
   b.style_div(&mut column, |s| {
      s.length(s.at.size[0], W_FULL);
      s.length(s.at.max_size[0], gpui_px(chrome::CONTENT_WIDTH));
   });

   column = b.push_div(column, hero(b, all));
   if !crate::settings::has_sidebar_pages() {
      column = b.push_div(column, tabs(b, ui));
      column = b.push_div(column, b.divider());
   }

   column = match ui.tab {
      Tab::Plugins => {
         let search = crate::modal::search_field(app, window);
         plugins::render_tab(b, column, all, ui, search)
      },
      Tab::Catalog => {
         let search = crate::modal::search_field(app, window);
         let installed: HashSet<String> = all.iter().map(|plugin| plugin.name.clone()).collect();
         catalog::render_tab(b, column, &installed, ui, search)
      },
      Tab::Themes => themes::render_tab(b, column),
      Tab::General => general::render_tab(b, column),
      Tab::Updater => general::about_tab(b, column),
   };

   page = b.push_div(page, column);
   b.write_any(page, sret);
}

/// The header above every tab: Ember's flame and name, how many plugins are
/// on, Reload All, then anything wrong or waiting. DevTools lives on the
/// Ember page and behind Ctrl+Shift+X.
fn hero(b: &Builder, all: &[PluginInfo]) -> RawDiv {
   let total = all.len();
   let enabled = all.iter().filter(|plugin| plugin.state.is_on()).count();
   let failed = crate::health::snapshot().feature_failures().len();
   let mut counts = if total == 0 {
      format!("v{} \u{b7} No plugins installed yet", crate::ember_update::VERSION)
   } else {
      format!("v{} \u{b7} {enabled} of {total} plugins on", crate::ember_update::VERSION)
   };
   if failed > 0 {
      let plural = if failed == 1 { "feature" } else { "features" };
      counts.push_str(&format!(" \u{b7} {failed} {plural} off on this build"));
   }

   let mut hero = b.v_stack(12.0);
   b.style_div(&mut hero, |s| {
      s.lengths(&s.at.border_widths, gpui_px(1.0));
      // A thicker top edge in Ember orange, like the cards of plugins that are on.
      s.length(s.at.border_widths[0], gpui_px(3.0));
      s.lengths(&s.at.corner_radii, gpui_px(12.0));
      s.lengths(&s.at.padding, gpui_px(18.0));
      s.hsla(s.at.border_color, Theme::alpha(b.theme.ember, 0.45));
      s.solid_background(Theme::alpha(b.theme.ember, 0.06));
   });
   let mut top = b.h_row(16.0, true);
   let mut brand = b.h_row(14.0, false);
   if let Some(logo) = logo(b, 44.0) {
      brand = b.push_div(brand, logo);
   }
   let mut names = b.v_stack(2.0);
   // The styled lines need optional symbols; a build without them still names
   // Ember and its version through the required text block.
   match (
      b.text_line_weighted("Ember", b.theme.text, 24.0, Some(700.0)),
      b.text_line(&counts, b.theme.muted, 13.0),
   ) {
      (Some(title), Some(sub)) => {
         names = b.push_div(names, title);
         names = b.push_div(names, sub);
      },
      _ => names = b.push_div(names, b.text_block("Ember", &counts)),
   }
   brand = b.push_div(brand, names);
   top = b.push_div(top, brand);

   let mut actions = b.h_row(8.0, false);
   actions = b.push_button(
      actions,
      "sunbird-header-reload",
      "Reload All",
      BtnVariant::Secondary,
      BtnSize::Medium,
      Action::ReloadAll,
   );
   top = b.push_div(top, actions);
   hero = b.push_div(hero, top);

   // What is wrong or waiting. A healthy, current build shows no chips.
   let mut chips = b.h_row(8.0, false);
   let mut shown = false;
   if crate::safe_mode::reason().is_some()
      && let Some(chip) = b.chip("Safe mode: plugins off", b.theme.danger, 0.16)
   {
      chips = b.push_div(chips, chip);
      shown = true;
   }
   let update = match crate::ember_update::state() {
      crate::ember_update::State::Ready { version } => Some(format!("Ember {version} ready: restart to update")),
      crate::ember_update::State::Downloading { version, .. } => {
         Some(format!("Downloading Ember {version}"))
      },
      _ => None,
   };
   if let Some(label) = update
      && let Some(chip) = b.chip(&label, b.theme.ember, 0.16)
   {
      chips = b.push_div(chips, chip);
      shown = true;
   }
   if !shown {
      return hero;
   }
   b.push_div(hero, chips)
}

/// Ember's flame in a rounded tile `px` wide, or nothing where icons cannot be
/// drawn.
pub(super) fn logo(b: &Builder, px: f32) -> Option<RawDiv> {
   const ALIGN_CENTER: u8 = 4;
   const JUSTIFY_CENTER: u8 = 3;
   let path = crate::icons::register(chrome::FLAME_SVG)?;
   let mut flame = crate::gpui::svg_any(path, gpui_px(px * 0.62), b.theme.ember)?;
   let mut tile = b.raw_div();
   tile = super::chain(b.sym.div_flex, tile);
   b.style_div(&mut tile, |s| {
      s.length(s.at.size[0], gpui_px(px));
      s.length(s.at.size[1], gpui_px(px));
      s.float(s.at.flex_shrink, 0.0);
      s.set(s.at.align_items, ALIGN_CENTER);
      s.set(s.at.justify_content, JUSTIFY_CENTER);
      s.lengths(&s.at.corner_radii, gpui_px(px * 0.27));
      s.solid_background(Theme::alpha(chrome::EMBER_GLOW, 0.16));
      s.lengths(&s.at.border_widths, gpui_px(1.0));
      s.hsla(s.at.border_color, Theme::alpha(b.theme.ember, 0.35));
   });
   b.push_any(&mut tile, &mut flame).then_some(tile)
}

/// A section title: a short Ember bar, then `title` in `color`.
pub(super) fn section_title(b: &Builder, title: &str, color: [f32; 4], px: f32) -> Option<RawDiv> {
   let label = b.text_line_weighted(title, color, px, Some(700.0))?;
   let mut bar = b.raw_div();
   b.style_div(&mut bar, |s| {
      s.length(s.at.size[0], gpui_px(3.0));
      s.length(s.at.size[1], gpui_px(px + 2.0));
      s.float(s.at.flex_shrink, 0.0);
      s.lengths(&s.at.corner_radii, gpui_px(2.0));
      s.solid_background(b.theme.ember);
   });
   let row = b.push_div(b.h_row(8.0, false), bar);
   Some(b.push_div(row, label))
}

/// The tab row shown when the native sidebar cannot host Ember's pages: plain
/// labels, the chosen one in the text color over an Ember underline.
fn tabs(b: &Builder, ui: &UiState) -> RawDiv {
   let mut bar = b.h_row(22.0, false);
   for tab in Tab::ALL.into_iter().filter(|tab| tab.shown()) {
      let chosen = ui.tab == tab;
      let color = if chosen { b.theme.text } else { b.theme.muted };
      let Some(mut label) = b.text_line_weighted(tab.title(), color, 15.0, Some(600.0)) else {
         // No styled text in this build: Mana's buttons still switch tabs.
         let variant = if chosen {
            BtnVariant::Primary
         } else {
            BtnVariant::Secondary
         };
         bar = b.push_button(
            bar,
            tab.id(),
            tab.title(),
            variant,
            BtnSize::Small,
            Action::SetTab(tab),
         );
         continue;
      };
      b.style_div(&mut label, |s| {
         s.length(s.at.padding[0], gpui_px(4.0));
         s.length(s.at.padding[2], gpui_px(6.0));
         s.length(s.at.border_widths[2], gpui_px(2.0));
         let line = if chosen {
            b.theme.ember
         } else {
            Theme::alpha(b.theme.ember, 0.0)
         };
         s.hsla(s.at.border_color, line);
      });
      bar = b.push_div(bar, b.clickable(label, Action::SetTab(tab)));
   }
   bar
}

/// A dropdown above the grid: its label, whether its menu shows, and each
/// option with whether it is the chosen one.
pub(super) struct Dropdown {
   pub(super) label:   &'static str,
   pub(super) open:    bool,
   pub(super) toggle:  Action,
   pub(super) options: Vec<(&'static str, bool, Action)>,
}

/// The toolbar: search, then the filter picker with `actions` beside it.
/// Returns what the search box holds.
pub(super) fn toolbar(
   b: &Builder,
   root: RawDiv,
   search: Option<PageField>,
   dropdown: &Dropdown,
   actions: RawDiv,
) -> (RawDiv, String) {
   let mut bar = b.card(10.0, 12.0, 10.0, 0.22);
   let mut query = String::new();
   if let Some(mut field) = search {
      let mut wrap = b.raw_div();
      b.style_div(&mut wrap, |s| s.length(s.at.size[0], W_FULL));
      if b.push_any(&mut wrap, &mut field.element) {
         bar = b.push_div(bar, wrap);
         query = field.text;
      }
   }

   let mut row = b.h_row(10.0, true);
   // Discord's own select, where this build has one.
   let mut native = false;
   let names: Vec<&str> = dropdown.options.iter().map(|&(label, ..)| label).collect();
   let chosen = dropdown.options.iter().position(|&(_, chosen, _)| chosen);
   let choose = register_action(Action::Choose(
      dropdown
         .options
         .iter()
         .map(|(.., action)| action.clone())
         .collect(),
   ));
   let id = match dropdown.toggle {
      Action::ToggleCatalogFilterMenu => "sunbird-catalog-filter",
      _ => "sunbird-plugin-filter",
   };
   if b.sym.div_push_any.is_some()
      && let Some(mut select) = native_select(id, &names, chosen, &raw const SELECT_FN_VTBL, choose)
   {
      let mut wrap = b.raw_div();
      b.style_div(&mut wrap, |s| s.length(s.at.size[0], gpui_px(190.0)));
      if b.push_any(&mut wrap, &mut select) {
         row = b.push_div(row, wrap);
         native = true;
      }
   }
   let menu = if native {
      None
   } else {
      let labels: Vec<(&str, bool)> = dropdown
         .options
         .iter()
         .map(|&(label, chosen, _)| (label, chosen))
         .collect();
      let (mut picker, picker_menu) =
         b.dropdown(dropdown.label, dropdown.open, &labels, false, |div, at| {
            let action = at.map_or_else(
               || dropdown.toggle.clone(),
               |at| dropdown.options[at].2.clone(),
            );
            b.clickable(div, action)
         });
      b.style_div(&mut picker, |s| s.length(s.at.size[0], gpui_px(190.0)));
      row = b.push_div(row, picker);
      picker_menu
   };
   row = b.push_div(row, actions);
   bar = b.push_div(bar, row);

   if let Some(mut menu) = menu {
      b.style_div(&mut menu, |s| s.length(s.at.size[0], gpui_px(190.0)));
      bar = b.push_div(bar, menu);
   }
   (b.push_div(root, bar), query)
}
