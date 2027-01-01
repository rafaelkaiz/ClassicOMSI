use super::takes_light_map;
use omsi_cfg::CfgFile;
use omsi_scenery::sco::SceneryObject;

fn sco(text: &str) -> SceneryObject {
    SceneryObject::parse(&CfgFile::from_str("junction.sco", text))
}

#[test]
fn a_junction_without_the_keyword_is_lit_as_its_road_outside_classic() {
    let plain = sco("[rendertype]\nsurface\n");
    assert!(takes_light_map(&plain, false));
    assert!(!takes_light_map(&plain, true));

    let mapped = sco("[LightMapMapping]\n");
    assert!(takes_light_map(&mapped, false));
    assert!(takes_light_map(&mapped, true));

    let unlit = sco("[rendertype]\nsurface\n\n[nomaplighting]\n");
    assert!(!takes_light_map(&unlit, false));
    assert!(!takes_light_map(&sco("[friendlyname]\nHouse\n"), false));
}
