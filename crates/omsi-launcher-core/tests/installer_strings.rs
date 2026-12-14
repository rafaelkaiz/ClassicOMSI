//! The Windows installer's own texts (`scripts/windows/installer-strings.nsh`) in every language
//! the installer lists: NSIS draws a missing one empty.

use std::collections::BTreeSet;
use std::path::Path;

fn script(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/windows")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_installer_language_has_every_text() {
    let installer = script("installer.nsi");
    let languages: Vec<String> = installer
        .lines()
        .filter_map(|l| l.trim().strip_prefix("!insertmacro MUI_LANGUAGE \""))
        .map(|l| l.trim_end_matches('"').to_uppercase())
        .collect();
    assert!(languages.len() > 1, "no languages read from installer.nsi");

    let strings = script("installer-strings.nsh");
    let mut texts = BTreeSet::new();
    let mut written = BTreeSet::new();
    for line in strings.lines().filter(|l| l.starts_with("LangString ")) {
        let mut parts = line.splitn(4, ' ').skip(1);
        let (Some(key), Some(language), Some(text)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("not a LangString: {line}");
        };
        let language = language.trim_start_matches("${LANG_").trim_end_matches('}');
        assert!(text.trim_matches('"').len() > 1, "an empty text: {line}");
        assert!(
            written.insert((key, language.to_string())),
            "written twice: {line}"
        );
        texts.insert(key);
    }

    let missing: Vec<String> = languages
        .iter()
        .flat_map(|language| texts.iter().map(move |key| (*key, language.clone())))
        .filter(|text| !written.contains(text))
        .map(|(key, language)| format!("{key} in {language}"))
        .collect();
    assert!(missing.is_empty(), "missing texts: {missing:#?}");
}
