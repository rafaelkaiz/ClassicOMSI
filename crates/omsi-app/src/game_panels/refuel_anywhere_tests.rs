use super::*;
use omsi_plugin::ui::Kind;

fn buttons(p: &Panel) -> Vec<String> {
    fn walk(e: &omsi_plugin::ui::Element, out: &mut Vec<String>) {
        match &e.kind {
            Kind::Button { .. } => out.extend(e.id.clone()),
            Kind::Row { children, .. } => children.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    p.children.iter().for_each(|c| walk(c, &mut out));
    out
}

#[test]
fn the_question_offers_the_pump_alone_the_pump_with_the_wash_and_no() {
    let p = panel(Some(0.42), Palette::CLASSICOMSI);
    assert_eq!(buttons(&p), ["refuel", "both", "no"]);
    assert_eq!(p.radius, Palette::CLASSICOMSI.radius);
}

#[test]
fn the_tank_is_shown_in_whole_per_cent() {
    assert!(tank_line(0.416).contains("42"));
    assert!(tank_line(7.0).contains("100"));
}
