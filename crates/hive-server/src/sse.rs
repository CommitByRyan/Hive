use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use futures_core::Stream;
use futures_util::stream::{self, StreamExt};
use hive_runtime::AgentDelta;
use hive_types::{EventEnvelope, MissionId};
use tokio::sync::broadcast;
use tokio::time::{sleep_until, Instant};

pub fn sse_stream(
    backlog: Vec<EventEnvelope>,
    rx: broadcast::Receiver<EventEnvelope>,
    latest_seq: Arc<AtomicU64>,
) -> impl Stream<Item = Result<Bytes, Infallible>> {
    let header =
        stream::once(async { Ok::<Bytes, Infallible>(Bytes::from_static(b"retry: 2500\n\n")) });
    let backlog = stream::iter(
        backlog
            .into_iter()
            .map(|envelope| Ok::<Bytes, Infallible>(Bytes::from(event_frame(&envelope)))),
    );

    let live = stream::unfold(
        (rx, latest_seq, Instant::now() + Duration::from_secs(20)),
        |(mut rx, latest_seq, deadline)| async move {
            let sleep = sleep_until(deadline);
            tokio::pin!(sleep);
            tokio::select! {
                received = rx.recv() => {
                    match received {
                        Ok(envelope) => {
                            let frame = Bytes::from(event_frame(&envelope));
                            Some((Ok(frame), (rx, latest_seq, Instant::now() + Duration::from_secs(20))))
                        }
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            let latest = latest_seq.load(Ordering::Relaxed);
                            let frame = Bytes::from(format!(
                                "event: hive.lagged\ndata: {{\"lagged\":{n},\"last_persisted_seq\":{latest}}}\n\n"
                            ));
                            Some((Ok(frame), (rx, latest_seq, Instant::now() + Duration::from_secs(20))))
                        }
                        Err(broadcast::error::RecvError::Closed) => None,
                    }
                }
                _ = &mut sleep => {
                    Some((Ok(Bytes::from_static(b": heartbeat\n\n")), (rx, latest_seq, Instant::now() + Duration::from_secs(20))))
                }
            }
        },
    );

    header.chain(backlog).chain(live)
}

fn event_frame(envelope: &EventEnvelope) -> String {
    let data = serde_json::to_string(envelope).unwrap_or_else(|_| "{}".to_owned());
    format!(
        "id: {}\nevent: {}\ndata: {}\n\n",
        envelope.seq,
        envelope.kind.as_str(),
        data
    )
}

/// Ephemeral `agent.delta` stream for one mission. Frames carry no `id` and no
/// `seq`: deltas never touch the `events` table. Deltas belonging to other
/// missions are filtered out; a 20s heartbeat keeps idle connections alive.
pub fn delta_stream(
    rx: broadcast::Receiver<AgentDelta>,
    mission_id: MissionId,
) -> impl Stream<Item = Result<Bytes, Infallible>> {
    stream::unfold(rx, move |mut rx| async move {
        loop {
            let received = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await;
            match received {
                Ok(Ok(delta)) if delta.mission_id == mission_id => {
                    return Some((
                        Ok::<Bytes, Infallible>(Bytes::from(delta_frame(&delta))),
                        rx,
                    ));
                }
                Ok(Ok(_)) => continue,
                Ok(Err(broadcast::error::RecvError::Lagged(n))) => {
                    let frame = Bytes::from(format!(
                        "event: agent.delta.lagged\ndata: {{\"dropped\":{n}}}\n\n"
                    ));
                    return Some((Ok(frame), rx));
                }
                Ok(Err(broadcast::error::RecvError::Closed)) => return None,
                Err(_elapsed) => {
                    return Some((
                        Ok::<Bytes, Infallible>(Bytes::from_static(b": heartbeat\n\n")),
                        rx,
                    ));
                }
            }
        }
    })
}

fn delta_frame(delta: &AgentDelta) -> String {
    let data = serde_json::to_string(delta).unwrap_or_else(|_| "{}".to_owned());
    format!("event: agent.delta\ndata: {}\n\n", data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use hive_runtime::AgentDeltaKind;
    use hive_types::{AgentSessionId, AttemptNo, NodeId, TurnId};

    fn delta(mission_id: MissionId, text: &str) -> AgentDelta {
        AgentDelta {
            mission_id,
            node_id: NodeId::new(),
            session_id: AgentSessionId::new(),
            turn_id: TurnId::new(),
            attempt_no: AttemptNo::FIRST,
            index: 0,
            kind: AgentDeltaKind::Text,
            delta: Some(text.to_owned()),
            model: "auto/auto".to_owned(),
            created_at_ms: 1,
            tool_call_id: None,
            tool_name: None,
            arguments: None,
            summary: None,
            finish_reason: None,
            code: None,
            message: None,
        }
    }

    #[tokio::test]
    async fn delta_stream_filters_other_missions() {
        let (tx, rx) = broadcast::channel(16);
        let target = MissionId::new();
        let other = MissionId::new();
        tx.send(delta(other, "skip")).expect("send");
        tx.send(delta(target, "keep")).expect("send");

        let stream = delta_stream(rx, target);
        tokio::pin!(stream);
        let frame = tokio::time::timeout(std::time::Duration::from_secs(2), stream.next())
            .await
            .expect("frame within timeout")
            .expect("frame present")
            .expect("ok frame");
        let text = String::from_utf8(frame.to_vec()).expect("utf8");
        assert!(
            text.starts_with("event: agent.delta\n"),
            "frame was {text:?}"
        );
        assert!(text.contains("\"delta\":\"keep\""), "frame was {text:?}");
        assert!(!text.contains("skip"), "frame was {text:?}");
    }
}
