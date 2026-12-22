//! NSH stacks siblings by layer. Keep the dock, card, rail and viewer together in `app::servers`.
//!
//! | Layer      | What                                  | Where               |
//! |------------|---------------------------------------|---------------------|
//! | `Base`     | the rail; the card: column, stage,    | the window          |
//! |            | chat panel, and in them the call bar, |                     |
//! |            | 加入, the composer, the toast         |                     |
//! | `Controls` | the dock                              | the window          |
//! | `Cover`    | the watched picture in 全屏, and over | the window          |
//! |            | it the picture viewer                 |                     |
//! | overlays   | popovers, menus, tooltips, the chip   | NSH's overlays, over|
//! |            | of a dragged person                   | the window's views  |
//! | windows    | settings, dialogs, the own share, the | windows of their own|
//! |            | share picker                          |                     |
//!
//! The floating controls at the window's foot never overlap, as each
//! keeps to its own span: the dock to the rail and the column, over the
//! column's foot; the call bar to the stage, which keeps `STAGE_MIN`,
//! wider than the bar; the composer to the chat panel, which narrows
//! first when the window is narrower than the one the app asks for.

use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Base,
    Controls,
    Cover,
}

/// `v` on `layer`.
pub fn on(v: View, layer: Layer) -> View {
    v.z_index(layer as i32)
}
