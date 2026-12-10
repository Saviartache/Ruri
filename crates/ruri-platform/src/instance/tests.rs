use super::*;
use std::path::PathBuf;
use tokio::sync::mpsc;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ruri-{name}"));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[tokio::test]
async fn concurrent_launch_reclaims_stale_socket_and_forwards_only_valid_commands() {
    let name = format!("test-{}", std::process::id());
    let dir = Fixture::new(&name);
    let owner = claim(Control::Background, &name, &dir.0).unwrap().unwrap();
    let endpoint = Endpoint::new(&name, &dir.0).unwrap();
    assert_eq!(endpoint.lock.parent(), Some(dir.0.as_path()));
    #[cfg(unix)]
    {
        let mut stale = owner.endpoint.listen().unwrap();
        stale.do_not_reclaim_name_on_drop();
    }

    let (sender, mut events) = mpsc::channel(8);
    let server = tokio::spawn(owner.serve(sender));
    let mut launches = JoinSet::new();
    for _ in 0..4 {
        let name = name.clone();
        let path = dir.0.clone();
        launches.spawn_blocking(move || claim(Control::Toggle, &name, &path).unwrap().is_none());
    }
    while let Some(launch) = launches.join_next().await {
        assert!(launch.unwrap());
    }
    for _ in 0..4 {
        assert_eq!(events.try_recv(), Ok(Control::Toggle));
    }

    let mut malformed = Stream::connect(endpoint.name().unwrap()).await.unwrap();
    malformed.write_all(&[b'R', 1, 255]).await.unwrap();
    assert!(malformed.read_u8().await.is_err());
    assert!(events.is_empty());
    drop(events);
    timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(claim(Control::Quit, &name, &dir.0).unwrap().is_none());
    assert!(claim(Control::Show, &name, &dir.0).unwrap().is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn never_reclaims_a_regular_file() {
    let name = format!("regular-{}", std::process::id());
    let dir = Fixture::new(&name);
    let endpoint = Endpoint::new(&name, &dir.0).unwrap();
    let socket = endpoint.lock.with_extension("sock");
    File::create_new(&socket).unwrap();
    let error = endpoint.listen().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(socket.is_file());
    std::fs::remove_file(socket).unwrap();
}

#[cfg(unix)]
#[test]
fn long_documents_path_keeps_the_socket_and_lock_in_the_project() {
    use std::os::unix::fs::FileTypeExt;
    use std::process::Command;

    // Run startup in a child so neither HOME nor its working directory affects other tests.
    if std::env::var_os("RURI_TEST_LONG_HOME").is_none() {
        let dir = Fixture::new(&format!("profile-{}", std::process::id()));
        let home = dir.0.join("x".repeat(110));
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("long_documents_path_keeps_the_socket_and_lock_in_the_project")
            .env("RURI_TEST_LONG_HOME", "1")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            home.join("Documents/Saviartache's Projects/k7m4q9x2")
                .is_dir()
        );
        return;
    }

    let owner = acquire(Control::Background).unwrap().unwrap();
    let root = PathBuf::from(std::env::var_os("HOME").unwrap())
        .join("Documents/Saviartache's Projects/k7m4q9x2");
    assert_eq!(owner.endpoint.lock.parent(), Some(root.as_path()));
    assert!(owner.endpoint.lock.is_file());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let _listener = owner.endpoint.listen().unwrap();
    let socket = owner.endpoint.lock.with_extension("sock");
    assert!(socket.metadata().unwrap().file_type().is_socket());
}
