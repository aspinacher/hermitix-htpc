//! 已购游戏解析测试（T-E8-05，spec：已购游戏.md §5）。
use hermit_steam::{parse_owned_games, OwnedFetchError};

#[test]
fn parses_normal_response() {
    let json = r#"{"response":{"game_count":2,"games":[
        {"appid":620,"name":"Portal 2","playtime_forever":135,"img_icon_url":"x"},
        {"appid":220,"name":"Half-Life 2","playtime_forever":0}]}}"#;
    let s = parse_owned_games(json).unwrap();
    assert_eq!(s.games.len(), 2);
    assert_eq!(s.games[0].appid, 620);
    assert_eq!(s.games[0].name, "Portal 2");
    assert_eq!(s.games[0].playtime_forever_mins, 135);
    assert_eq!(s.games[1].playtime_forever_mins, 0);
}

#[test]
fn empty_games_is_not_error() {
    let json = r#"{"response":{"game_count":0}}"#;
    let s = parse_owned_games(json).unwrap();
    assert!(s.games.is_empty());
}

#[test]
fn privacy_null_response_is_empty() {
    let json = r#"{"response":null}"#;
    let s = parse_owned_games(json).unwrap();
    assert!(s.games.is_empty());
}

#[test]
fn malformed_json_is_error() {
    assert_eq!(parse_owned_games("not json"), Err(OwnedFetchError::Malformed));
    assert_eq!(parse_owned_games(r#"{"nope":1}"#), Err(OwnedFetchError::Malformed));
}

#[test]
fn skips_incomplete_entries() {
    let json = r#"{"response":{"games":[{"appid":1,"name":""},{"name":"no-appid"},{"appid":9,"name":"OK"}]}}"#;
    let s = parse_owned_games(json).unwrap();
    assert_eq!(s.games.len(), 1);
    assert_eq!(s.games[0].appid, 9);
}
