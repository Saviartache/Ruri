#![cfg(feature = "io")]

use ruri_protocol::{MAX_FRAME, read_frame, write_frame};
use std::io::ErrorKind;
use tokio::io::{AsyncWriteExt, BufReader, duplex};

#[tokio::test]
async fn cancellation_preserves_partial_input_and_following_frames() {
    let (mut client, stream) = duplex(16);
    let mut reader = BufReader::new(stream);
    let mut buffer = Vec::new();
    client.write_all(b"12").await.unwrap();
    tokio::select! {
        biased;
        value = read_frame::<_, u64>(&mut reader, &mut buffer) => panic!("{value:?}"),
        _ = tokio::task::yield_now() => {}
    }
    assert_eq!(buffer, b"12");
    client.write_all(b"3\n456\n").await.unwrap();
    drop(client);
    for expected in [Some(123_u64), Some(456), None] {
        let next = read_frame(&mut reader, &mut buffer).await.unwrap();
        assert_eq!(next, expected);
    }
}

#[tokio::test]
async fn malformed_or_truncated_input_is_not_clean_eof() {
    for (mut bytes, expected) in [
        (&b"abc\n"[..], ErrorKind::InvalidData),
        (&b"42"[..], ErrorKind::UnexpectedEof),
    ] {
        let error = read_frame::<_, u64>(&mut bytes, &mut Vec::new())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), expected);
    }
}

#[tokio::test]
async fn exact_limit_round_trips_and_oversize_is_rejected_before_copying() {
    let mut value = "x".repeat(MAX_FRAME - 2);
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &value).await.unwrap();
    assert_eq!(bytes.len(), MAX_FRAME + 1);
    let decoded = read_frame::<_, String>(&mut bytes.as_slice(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(decoded.as_ref(), Some(&value));
    value.push('x');
    let before = bytes.len();
    assert!(write_frame(&mut bytes, &value).await.is_err());
    assert_eq!(bytes.len(), before);
    bytes.insert(0, b' ');
    let mut buffer = Vec::new();
    let result = read_frame::<_, String>(&mut bytes.as_slice(), &mut buffer).await;
    assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(buffer.capacity(), 0);
}
