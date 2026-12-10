use super::*;

#[test]
fn dpapi_round_trip_is_bound_to_the_kind_of_data() {
    let text = "Пример".as_bytes();
    let file = PrivateFile::Snippets;
    let mut encrypted = file.crypt(text, true).unwrap();
    assert_ne!(encrypted, text);
    assert_eq!(file.crypt(&encrypted, false).unwrap(), text);
    assert!(PrivateFile::Clipboard.crypt(&encrypted, false).is_err());
    encrypted[0] ^= 1;
    assert!(file.crypt(&encrypted, false).is_err());
}
