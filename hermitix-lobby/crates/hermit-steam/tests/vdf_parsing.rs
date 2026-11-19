//! VDF 解析与 Steam 库读取测试（T-E8-01/02）。
use hermit_steam::{find_steam_roots, parse_library_folders, parse_vdf, read_installed_apps, steam_uri};

fn libfolders_fixture() -> &'static str {
    r#"
"libraryfolders"
{
    "0"
    {
        "path" "C:\\Program Files (x86)\\Steam"
        "label" ""
    }
    "1"
    {
        "path" "D:\\SteamLibrary"
        "label" ""
    }
}
"#
}

#[test]
fn parses_vdf_basic() {
    let v = parse_vdf(r#"
"AppState"
{
    "appid"      "620"
    "name"       "Portal 2"
    "installdir" "Portal 2"
    "SizeOnDisk" "4242531968"
}
"#).unwrap();
    assert_eq!(v.path("AppState/appid").and_then(|x| x.as_str()), Some("620"));
    assert_eq!(v.path("AppState/name").and_then(|x| x.as_str()), Some("Portal 2"));
}

#[test]
fn tolerates_bad_trailing_content() {
    let v = parse_vdf(r#"
"AppState"
{
    "appid" "620"
    "name" "Portal 2"
"#).unwrap();
    assert_eq!(v.path("AppState/appid").and_then(|x| x.as_str()), Some("620"));
}

#[test]
fn tolerates_comments_and_escapes() {
    let v = parse_vdf(r#"
"AppState"
{
    "name" "Half \"Life\" 2"
}
"#).unwrap();
    let name = v.path("AppState/name").and_then(|x| x.as_str()).unwrap_or("");
    assert!(name.contains("Life"), "got: {name}");
}

#[test]
fn steam_uri_format() {
    assert_eq!(steam_uri("rungameid", "620"), "steam://rungameid/620");
    assert_eq!(steam_uri("install", "620"), "steam://install/620");
}

#[test]
fn library_folders_and_apps_end_to_end() {
    let dir = std::env::temp_dir().join(format!("hermit-steam-{}", std::process::id()));
    let lib = dir.join("SteamLibrary");
    std::fs::create_dir_all(lib.join("steamapps")).unwrap();
    let fixture = libfolders_fixture().replace("\\\\", "\\");
    std::fs::write(lib.join("steamapps").join("libraryfolders.vdf"), fixture).unwrap();
    std::fs::write(
        lib.join("steamapps").join("appmanifest_620.acf"),
        "\"AppState\"\n{\n\"appid\" \"620\"\n\"name\" \"Portal 2\"\n\"installdir\" \"Portal 2\"\n\"SizeOnDisk\" \"4242531968\"\n}",
    )
    .unwrap();
    std::fs::write(
        lib.join("steamapps").join("appmanifest_broken.acf"),
        "garbage {{{{{{",
    )
    .unwrap();

    let apps = read_installed_apps(&lib);
    assert_eq!(apps.len(), 1, "broken acf must be isolated");
    assert_eq!(apps[0].appid, "620");
    assert_eq!(apps[0].name, "Portal 2");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn find_roots_and_folders_smoke() {
    let roots = find_steam_roots();
    for r in &roots {
        let folders = parse_library_folders(r);
        assert!(!folders.is_empty());
    }
}
