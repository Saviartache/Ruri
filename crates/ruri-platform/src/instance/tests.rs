use super::*;
use tokio::sync::mpsc;

#[tokio::test]
async fn concurrent_launch_reclaims_stale_socket_and_forwards_only_valid_commands() {
    let name = format!("test-{}", std::process::id());
    let owner = claim(Control::Background, &name).unwrap().unwrap();
    let endpoint = Endpoint::new(&name).unwrap();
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
        launches.spawn_blocking(move || claim(Control::Toggle, &name).unwrap().is_none());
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
    assert!(claim(Control::Quit, &name).unwrap().is_none());
    assert!(claim(Control::Show, &name).unwrap().is_some());
    std::fs::remove_file(endpoint.lock).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn never_reclaims_a_regular_file() {
    let name = format!("regular-{}", std::process::id());
    let endpoint = Endpoint::new(&name).unwrap();
    let socket = endpoint.lock.with_extension("sock");
    File::create_new(&socket).unwrap();
    let error = endpoint.listen().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(socket.is_file());
    std::fs::remove_file(socket).unwrap();
}
