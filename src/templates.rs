#[test]
fn templates_deserialize_through_the_application_schemas() {
    let session: crate::session::Session =
        serde_json::from_str(include_str!("../templates/session.example.pivision")).unwrap();
    assert_eq!(session.version, crate::model::PIPELINE_VERSION);
    assert_eq!(
        session.settings.resolution,
        crate::model::OutputResolution::PiVision3072x1806
    );
    assert!(!session.pages[0].analyzed);
    let preferences: crate::preferences::Preferences =
        serde_json::from_str(include_str!("../templates/preferences.example.json")).unwrap();
    assert_eq!(preferences.theme, crate::preferences::Theme::Light);
    let contract: crate::hmi_seg::Contract =
        serde_json::from_str(include_str!("../templates/hmi_canvas_seg.example.json")).unwrap();
    contract.validate().unwrap();
    let rows = crate::inventory::decode(include_bytes!("../templates/tag_map.example.csv"), "csv")
        .unwrap();
    let geometry: crate::processing::ImageGeometry =
        serde_json::from_str(&rows[0].geometry).unwrap();
    assert!(geometry.valid());
    assert_eq!(rows[0].text, "PT-201A");
}
