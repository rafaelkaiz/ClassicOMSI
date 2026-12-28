//! The question before the bus is refuelled or washed away from a petrol station or a depot
//! (the "Refuel anywhere" setting; OMSI 2 has neither).

use super::{button, card, el, grow_row, note, row, title};
use omsi_plugin::ui::{Anchor, Kind, Panel, RowAlign};
use omsi_ui::theme::Palette;

pub(crate) fn panel(tank: Option<f32>, pal: Palette) -> Panel {
    let mut lines = vec![row(
        vec![
            el(
                None,
                Kind::Icon {
                    name: "omsi_refuel".into(),
                    size: 22.0,
                },
            ),
            title(&omsi_ui::tr("Refuel anywhere")),
        ],
        RowAlign::Start,
    )];
    lines.push(note(
        &omsi_ui::tr(
            "Are you sure you want to refuel or wash the bus away from a petrol station or depot?",
        ),
        pal,
    ));
    if let Some(tank) = tank {
        lines.push(note(&tank_line(tank), pal));
    }
    lines.push(grow_row(vec![
        button("refuel", &omsi_ui::tr("Yes, refuel only"), None),
        button("both", &omsi_ui::tr("Yes, refuel and wash"), None),
    ]));
    lines.push(grow_row(vec![button(
        "no",
        &omsi_ui::tr("No"),
        Some("close"),
    )]));
    card(Anchor::Center, 0.0, 0.0, 420.0, 236, pal, lines)
}

pub(crate) fn tank_line(tank: f32) -> String {
    omsi_ui::i18n::tr_fill(
        "Tank: {percent} %",
        &[("{percent}", &format!("{:.0}", tank.clamp(0.0, 1.0) * 100.0))],
    )
}

/// The tank as the bus's script says it (`tank_percent`, as the info line shows it).
pub(crate) fn tank_of(app: &crate::App) -> Option<f32> {
    app.player
        .as_ref()?
        .vehicle
        .var("tank_percent")
        .filter(|v| v.is_finite())
}

/// (the bus gone, or the host's leave withdrawn: no question left to answer)
pub(crate) fn forget_gone(app: &mut crate::App) {
    if app.menus.game_panels.fuel_ask.is_some() && (app.player.is_none() || !app.refuel_anywhere())
    {
        app.menus.game_panels.fuel_ask = None;
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    let Some(by) = app.menus.game_panels.fuel_ask.take() else {
        return;
    };
    if !app.refuel_anywhere() {
        return;
    }
    match el {
        "refuel" => app.start_pump("refuel", by, false),
        "both" => app.start_pump("refuel", by, true),
        _ => {}
    }
}

#[cfg(test)]
#[path = "refuel_anywhere_tests.rs"]
mod tests;
