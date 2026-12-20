//! The Ember page's palette and metrics, so every tab draws from one theme
//! instead of re-reading Discord's tokens in each card. The page follows
//! Discord's own settings: flat surfaces a step off the background, hairline
//! dividers, uppercase muted headings. Ember's orange is kept to its logo and
//! the chosen tab; Discord's tokens fill in everything else, so the page
//! follows the light, dark and custom themes.

use crate::mana_theme::{
   color_to_hsla,
   sunbird_palette,
};

/// The widest the content column grows, in logical pixels. Discord's settings
/// pane is much wider on a large window, and a full-width form reads badly.
pub(super) const CONTENT_WIDTH: f32 = 740.0;

/// Corner radii: cards and groups, then inputs and small buttons. Pills and
/// switches are fully round ([`PILL`]).
pub(super) const CARD_RADIUS: f32 = 8.0;
pub(super) const SMALL_RADIUS: f32 = 4.0;
pub(super) const PILL: f32 = 9999.0;

/// Ember orange, `#FF6B2C`, as GPUI `[h, s, l, a]`.
pub(super) const EMBER: [f32; 4] = [0.0498, 1.0, 0.586, 1.0];

/// The logo tile's gradient, `#FF8A3D` at the top left to `#D93A1E`.
pub(super) const LOGO_TOP: [f32; 4] = [0.0661, 1.0, 0.620, 1.0];
pub(super) const LOGO_BOTTOM: [f32; 4] = [0.0242, 0.757, 0.484, 1.0];
/// The logo's flame, a warm white, `#FFF4E6`.
pub(super) const LOGO_FLAME: [f32; 4] = [0.0952, 1.0, 0.951, 1.0];
/// The logo's glowing core, `#FFC233`.
pub(super) const LOGO_CORE: [f32; 4] = [0.117, 1.0, 0.600, 1.0];

/// The core [`FLAME_SVG`] cuts out, drawn on its own in [`LOGO_CORE`].
pub(super) const FLAME_CORE_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 \
   0 24 24\"><path d=\"M12 12.6c-.4 1.7-2.1 2.6-2.1 4.4a2.1 2.1 0 0 0 4.2 0c0-1.6-1.3-2.7-2.1-4.4Z\"/></svg>";

/// Ember's flame: an outer flame with its core cut out.
pub(super) const FLAME_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 \
   24\"><path fill-rule=\"evenodd\" d=\"M12.6 1.6c.5 3.3-1.3 5.3-3 7.2C7.9 10.7 6 12.7 6 15.6a6 6 0 0 0 \
   12 0c0-2.6-1.2-4.6-2.6-6 .1 1.7-.5 3-1.8 3.7.5-3.1-.5-6-1-11.7ZM12 12.6c-.4 1.7-2.1 2.6-2.1 4.4a2.1 \
   2.1 0 0 0 4.2 0c0-1.6-1.3-2.7-2.1-4.4Z\"/></svg>";

/// Discord's live palette as GPUI `[h, s, l, a]` colors, read once per frame.
#[derive(Clone, Copy)]
pub(super) struct Theme {
   pub(super) text:     [f32; 4],
   pub(super) muted:    [f32; 4],
   pub(super) accent:   [f32; 4],
   pub(super) danger:   [f32; 4],
   pub(super) positive: [f32; 4],
   pub(super) border:   [f32; 4],
   pub(super) code:     [f32; 4],
   /// [`EMBER`], for what is Ember's own.
   pub(super) ember:    [f32; 4],
   /// A card or group, a step off the settings background. A tint of the
   /// text color, so it lifts off whatever a theme paints behind it.
   pub(super) surface:  [f32; 4],
   /// [`Self::surface`] under the pointer.
   pub(super) hover:    [f32; 4],
}

impl Theme {
   /// The palette Discord paints with right now.
   pub(super) fn live() -> Self {
      let pal = sunbird_palette();
      Self {
         text:     color_to_hsla(pal.text, None),
         muted:    color_to_hsla(pal.text_muted, None),
         accent:   color_to_hsla(pal.accent, None),
         danger:   color_to_hsla(pal.danger, None),
         positive: color_to_hsla(pal.positive, None),
         border:   color_to_hsla(pal.border, None),
         code:     color_to_hsla(pal.bg_code, None),
         ember:    EMBER,
         surface:  Self::alpha(color_to_hsla(pal.text, None), 0.035),
         hover:    Self::alpha(color_to_hsla(pal.text, None), 0.07),
      }
   }

   /// `color` with only its alpha replaced.
   #[must_use]
   pub(super) const fn alpha(color: [f32; 4], alpha: f32) -> [f32; 4] {
      [color[0], color[1], color[2], alpha]
   }
}
