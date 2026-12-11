use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn concurrent_workers_use_one_private_key_and_reject_tampering() {
    let dir = std::env::temp_dir().join(format!("ruri-keys-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("test.key");
    let encrypt = || crypt(&path, "snippet", b"private text", true).unwrap();
    assert!(crypt(&path, "snippet", &[0; 32], false).is_err());
    assert!(!path.exists());
    let (mut a, b) = std::thread::scope(|s| {
        let worker = s.spawn(encrypt);
        (encrypt(), worker.join().unwrap())
    });
    assert_ne!(a, b);
    for data in [&a, &b] {
        assert_eq!(
            crypt(&path, "snippet", data, false).unwrap(),
            b"private text"
        );
        assert!(crypt(&path, "clipboard", data, false).is_err());
    }
    a[0] ^= 1;
    assert!(crypt(&path, "snippet", &a, false).is_err());
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(crypt(&path, "snippet", &b, false).is_err());
    fs::remove_dir_all(dir).unwrap();
}
