//! The interface theme as the settings have it, put in force.

use crate::settings::Settings;

/// The theme pack over the light or dark look, the light one on its cream sheet when the
/// theme is Paper. (A change of sheet alone is not one `themes::sync` sees: it is asked twice.)
pub(crate) fn sync(s: &Settings) {
    let light = s.is_light_theme();
    if omsi_ui::theme::set_paper(s.is_paper_theme()) {
        crate::themes::sync(&s.ui_theme_pack, !light);
    }
    crate::themes::sync(&s.ui_theme_pack, light);
}
