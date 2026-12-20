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

/// The banner above every tab: Ember's flame, its name and version pill,
/// how many plugins are on, and anything waiting (safe mode, an update) inline,
/// with a compact Reload All at the far side. Borderless, over a hairline.
fn hero(b: &Builder, all: &[PluginInfo]) -> RawDiv {
   let total = all.len();
   let enabled = all.iter().filter(|plugin| plugin.state.is_on()).count();
   let failed = crate::health::snapshot().feature_failures().len();
   let mut status = if total == 0 {
      "No plugins installed yet".to_owned()
   } else {
      format!("{enabled} of {total} plugins on")
   };
   if failed > 0 {
      let plural = if failed == 1 { "feature" } else { "features" };
      status.push_str(&format!(" \u{b7} {failed} {plural} off on this Discord build"));
   }

   let mut hero = b.v_stack(16.0);
   let mut top = b.h_row(16.0, true);
   let mut brand = b.h_row(12.0, false);
   if let Some(logo) = logo(b, 40.0) {
      brand = b.push_div(brand, logo);
   }
   let mut names = b.v_stack(3.0);
   match (
      b.text_line_weighted("Ember", b.theme.text, 20.0, Some(700.0)),
      b.text_line(&status, b.theme.muted, 13.0),
   ) {
      (Some(title), Some(sub)) => {
         let mut line = b.h_row(8.0, false);
         line = b.push_div(line, title);
         if let Some(pill) =
            b.chip(&format!("v{}", crate::ember_update::VERSION), b.theme.muted, 0.14)
         {
            line = b.push_div(line, pill);
         }
         if crate::safe_mode::reason().is_some()
            && let Some(chip) = b.chip("Safe mode", b.theme.danger, 0.16)
         {
            line = b.push_div(line, chip);
         }
         let update = match crate::ember_update::state() {
            crate::ember_update::State::Ready { version } => {
               Some(format!("{version} ready \u{b7} restart to update"))
            },
            crate::ember_update::State::Downloading { version, .. } => {
               Some(format!("Downloading {version}"))
            },
            _ => None,
         };
         if let Some(label) = update
            && let Some(chip) = b.chip(&label, b.theme.ember, 0.16)
         {
            line = b.push_div(line, chip);
         }
         names = b.push_div(names, line);
         names = b.push_div(names, sub);
      },
      _ => {
         let title = format!("Ember v{}", crate::ember_update::VERSION);
         names = b.push_div(names, b.text_block(&title, &status));
      },
   }
   brand = b.push_div(brand, names);
   top = b.push_div(top, brand);
   top = b.push_button(
      top,
      "sunbird-header-reload",
      "Reload All",
      BtnVariant::Secondary,
      BtnSize::Small,
      Action::ReloadAll,
   );
   hero = b.push_div(hero, top);
   b.push_div(hero, b.divider())
}

/// Ember's logo, `px` wide: a warm white flame with a glowing amber core on
/// an orange-to-red tile with a soft light edge. Nothing where icons cannot
/// be drawn.
pub(super) fn logo(b: &Builder, px: f32) -> Option<RawDiv> {
   // Taffy's order: Start, End, FlexStart, FlexEnd, Center.
   const CENTER: u8 = 4;
   const POSITION_ABSOLUTE: u8 = 1;
   // The flame's box in its 24-unit view box is x 6..18, y 1.6..21.6: its
   // middle sits 0.4 units above the view box's, so the stack moves down.
   let size = px * 0.84;
   let nudge = size * 0.4 / 24.0;

   let flame_path = crate::icons::register(chrome::FLAME_SVG)?;
   let mut flame = crate::gpui::svg_any(flame_path, gpui_px(size), chrome::LOGO_FLAME)?;
   let mut stack = b.raw_div();
   b.style_div(&mut stack, |s| {
      s.length(s.at.size[0], gpui_px(size));
      s.length(s.at.size[1], gpui_px(size));
      s.length(s.at.margin[0], gpui_px(nudge * 2.0));
   });
   if !b.push_any(&mut stack, &mut flame) {
      return None;
   }
   // The core sits in the hole the flame leaves, in the same box.
   if let Some(core_path) = crate::icons::register(chrome::FLAME_CORE_SVG)
      && let Some(mut core) = crate::gpui::svg_any(core_path, gpui_px(size), chrome::LOGO_CORE)
   {
      let mut layer = b.raw_div();
      b.style_div(&mut layer, |s| {
         s.set(s.at.position, POSITION_ABSOLUTE);
         s.lengths(&s.at.inset, gpui_px(0.0));
      });
      if b.push_any(&mut layer, &mut core) {
         stack = b.push_div(stack, layer);
      }
   }

   let radius = px * 0.28;
   // A light sheen over the top of the tile, fading out by its middle.
   let mut sheen = b.raw_div();
   b.style_div(&mut sheen, |s| {
      s.set(s.at.position, POSITION_ABSOLUTE);
      s.lengths(&s.at.inset, gpui_px(0.0));
      s.lengths(&s.at.corner_radii, gpui_px(radius));
      s.gradient_background(180.0, [0.0, 0.0, 1.0, 0.20], [0.0, 0.0, 1.0, 0.0]);
   });

   let mut tile = b.raw_div();
   tile = super::chain(b.sym.div_flex, tile);
   b.style_div(&mut tile, |s| {
      s.length(s.at.size[0], gpui_px(px));
      s.length(s.at.size[1], gpui_px(px));
      s.float(s.at.flex_shrink, 0.0);
      s.set(s.at.align_items, CENTER);
      s.set(s.at.justify_content, CENTER);
      s.lengths(&s.at.corner_radii, gpui_px(radius));
      s.gradient_background(135.0, chrome::LOGO_TOP, chrome::LOGO_BOTTOM);
      s.lengths(&s.at.border_widths, gpui_px(1.0));
      s.hsla(s.at.border_color, [0.0, 0.0, 1.0, 0.22]);
   });
   tile = b.push_div(tile, sheen);
   Some(b.push_div(tile, stack))
}

/// A section heading as Discord's settings draw theirs: uppercase, 12 px,
/// bold and muted, with more space above than below.
pub(super) fn section_title(b: &Builder, title: &str) -> Option<RawDiv> {
   let mut label =
      b.text_line_weighted(&title.to_uppercase(), b.theme.muted, 12.0, Some(700.0))?;
   b.style_div(&mut label, |s| {
      s.length(s.at.padding[0], gpui_px(12.0));
      s.length(s.at.padding[2], gpui_px(0.0));
   });
   Some(label)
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
   const ALIGN_CENTER: u8 = 4;
   // Search, the filter and the tool buttons on one row, as Discord's own
   // list pages lay them out, with no box around them.
   let mut bar = b.v_stack(8.0);
   let mut query = String::new();
   let mut row = b.h_row(8.0, false);
   b.style_div(&mut row, |s| {
      s.length(s.at.size[0], W_FULL);
      s.set(s.at.align_items, ALIGN_CENTER);
   });
   if let Some(mut field) = search {
      let mut wrap = b.raw_div();
      b.style_div(&mut wrap, |s| {
         s.length(s.at.min_size[0], gpui_px(0.0));
         s.float(s.at.flex_shrink, 1.0);
         if let Some(grow) = s.at.flex_grow {
            s.float(grow, 1.0);
         } else {
            s.length(s.at.size[0], W_FULL);
         }
      });
      if b.push_any(&mut wrap, &mut field.element) {
         row = b.push_div(row, wrap);
         query = field.text;
      }
   }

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
      b.style_div(&mut wrap, |s| {
         s.length(s.at.size[0], gpui_px(150.0));
         s.float(s.at.flex_shrink, 0.0);
      });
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
      b.style_div(&mut picker, |s| {
         s.length(s.at.size[0], gpui_px(150.0));
         s.float(s.at.flex_shrink, 0.0);
      });
      row = b.push_div(row, picker);
      picker_menu
   };
   // The tool buttons share one quiet surface, like a segmented control.
   let mut tools = actions;
   b.style_div(&mut tools, |s| {
      s.float(s.at.flex_shrink, 0.0);
      s.lengths(&s.at.padding, gpui_px(2.0));
      s.lengths(&s.at.corner_radii, gpui_px(chrome::CARD_RADIUS));
      s.solid_background(b.theme.surface);
   });
   row = b.push_div(row, tools);
   bar = b.push_div(bar, row);

   if let Some(mut menu) = menu {
      b.style_div(&mut menu, |s| s.length(s.at.size[0], gpui_px(150.0)));
      bar = b.push_div(bar, menu);
   }
   (b.push_div(root, bar), query)
}
