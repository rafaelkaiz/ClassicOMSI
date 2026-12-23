use super::is_police;

#[test]
fn police_cars_are_known_by_their_name() {
    for f in [
        "Vehicles/AI_Cars_S3D_PL_repack/MR6_Peugeot_5008/Car_FR_police.ovh",
        "Polizei",
        "Vehicles/WH_UK_AI_AOL/_Road/_Emergency/policecar_alert.ovh",
        "Vehicles/HC_KIPKW5/ai_hckipkw5_polizei_active.ovh",
        "Vehicles/Skoda_Yeti/Skoda_Yeti_Policja.ovh",
    ] {
        assert!(is_police(f), "{f}");
    }
    assert!(!is_police("Vehicles/VW_Golf_2/AI_VW_Golf_2.bus"));
    assert!(!is_police("Vehicles/MB_T1/ai_mb_t1_rtw.ovh"));
}
