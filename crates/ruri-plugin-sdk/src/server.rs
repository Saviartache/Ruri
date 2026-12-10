use super::*;
use std::{collections::HashMap, io, time::Duration};
use tokio::io::BufReader;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

type Reply = Result<Outcome, RpcError>;
type Jobs = HashMap<u64, (AbortHandle, Arc<AtomicBool>)>;

fn cancel(jobs: &mut Jobs, id: u64) {
    if let Some((task, flag)) = jobs.remove(&id) {
        flag.store(true, Ordering::Release);
        task.abort();
    }
}

async fn reply(tx: &mpsc::Sender<Response>, id: u64, result: Reply) -> io::Result<()> {
    let response = match result {
        Ok(result) => Response::Success { id, result },
        Err(error) => Response::Failure { id, error },
    };
    tx.send(response)
        .await
        .map_err(|_| io::ErrorKind::BrokenPipe.into())
}

async fn dispatch(
    plugin: Arc<impl Plugin>,
    request: Request,
    sender: mpsc::Sender<Response>,
    cancelled: Arc<AtomicBool>,
) -> (u64, Reply) {
    let id = request.id;
    let result = match request.method {
        Method::Search(search) if search.limit <= 100 && search.query.len() <= 8192 => {
            let duration = Duration::from_millis(search.timeout_ms.clamp(1, 30_000));
            let output = Output {
                sender,
                cancelled: cancelled.clone(),
                id,
                session: search.session_id,
                query: search.query_id,
            };
            timeout(duration, plugin.search(search, output))
                .await
                .unwrap_or_else(|_| {
                    Err(RpcError::new(tr(
                        "search timed out",
                        "Время поиска истекло",
                    )))
                })
        }
        Method::Search(_) => Err(RpcError::new(tr(
            "search limits exceeded",
            "Превышены ограничения поиска",
        ))),
        other => plugin.invoke(other).await,
    };
    cancelled.store(true, Ordering::Release);
    (id, result)
}

async fn decode(
    frame: serde_json::Value,
    tx: &mpsc::Sender<Response>,
) -> io::Result<Option<Request>> {
    let id = frame.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
    match serde_json::from_value(frame) {
        Ok(request) => Ok(Some(request)),
        Err(_) => {
            let error = RpcError {
                code: -32601,
                message: tr(
                    "unknown method or invalid request",
                    "Неизвестный метод или неверный запрос",
                )
                .into(),
            };
            reply(tx, id, Err(error)).await?;
            Ok(None)
        }
    }
}

async fn listen(plugin: Arc<impl Plugin>, tx: mpsc::Sender<Response>) -> io::Result<()> {
    let mut reader = BufReader::new(tokio::io::stdin());
    let mut buffer = Vec::new();
    let mut tasks = JoinSet::new();
    let mut jobs = Jobs::new();
    let mut ready = false;
    let shutdown = loop {
        let frame = tokio::select! {
            biased;
            Some(job) = tasks.join_next(), if !tasks.is_empty() => {
                match job {
                    Ok((id, result)) if jobs.remove(&id).is_some() => reply(&tx, id, result).await?,
                    Err(error) if error.is_panic() => {
                        return Err(io::Error::other(tr("handler failed", "Ошибка обработчика")));
                    }
                    _ => {}
                }
                continue;
            }
            frame = read_frame(&mut reader, &mut buffer) => frame?,
        };
        let Some(frame) = frame else { break None };
        let Some(request) = decode(frame, &tx).await? else {
            continue;
        };
        let id = request.id;
        let result = match request.method {
            Method::Shutdown => break Some(id),
            Method::Initialize {
                protocol_version: VERSION,
                settings,
            } if !ready => {
                let result = plugin.initialize(settings).await;
                ready = result.is_ok();
                result.map(|_| Outcome::Ready {
                    protocol_version: VERSION,
                })
            }
            Method::Initialize { .. } => Err(RpcError::new(tr(
                "invalid handshake",
                "Не удалось согласовать параметры подключения",
            ))),
            _ if !ready => Err(RpcError::new(tr(
                "initialization required",
                "Сначала инициализируйте плагин",
            ))),
            Method::Cancel { request_id } => {
                cancel(&mut jobs, request_id);
                Ok(Outcome::None)
            }
            Method::ConfigUpdate { settings } => {
                stop(&mut jobs, &mut tasks).await;
                plugin.initialize(settings).await.map(|_| Outcome::None)
            }
            _ if jobs.len() >= 4 || jobs.contains_key(&id) => {
                Err(RpcError::new(tr("busy", "Плагин занят")))
            }
            _ => {
                let flag = Arc::new(AtomicBool::new(false));
                let job = tasks.spawn(dispatch(plugin.clone(), request, tx.clone(), flag.clone()));
                jobs.insert(id, (job, flag));
                continue;
            }
        };
        reply(&tx, id, result).await?;
    };
    stop(&mut jobs, &mut tasks).await;
    plugin.shutdown().await;
    if let Some(id) = shutdown {
        reply(&tx, id, Ok(Outcome::None)).await?;
    }
    Ok(())
}

async fn stop(jobs: &mut Jobs, tasks: &mut JoinSet<(u64, Reply)>) {
    for (_, (_, flag)) in jobs.drain() {
        flag.store(true, Ordering::Release);
    }
    tasks.shutdown().await;
}

pub(super) async fn serve(plugin: Arc<impl Plugin>) -> io::Result<()> {
    let (tx, mut rx) = mpsc::channel::<Response>(8);
    let writer = async move {
        let mut out = tokio::io::stdout();
        while let Some(response) = rx.recv().await {
            write_frame(&mut out, &response).await?;
        }
        Ok::<_, io::Error>(())
    };
    tokio::try_join!(listen(plugin, tx), writer)?;
    Ok(())
}
