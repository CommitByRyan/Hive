//! Incremental token-level delta emission from a streaming chat completion.

use std::collections::BTreeSet;

use crate::accumulate::StreamAccumulator;
use crate::error::LlmError;
use crate::sse::{SseEvent, SseParser};
use crate::transport::ChatTransport;
use crate::wire::{ChatChunk, ChatRequest};

/// One incremental event lifted from a streamed completion. Tool-call argument
/// fragments are accumulated and delivered as a single [`StreamDelta::ToolCallEnd`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StreamDelta {
    Text {
        delta: String,
    },
    ToolCallStart {
        index: usize,
        id: Option<String>,
        name: Option<String>,
    },
    ToolCallEnd {
        index: usize,
        arguments: String,
    },
}

/// Drive a streaming request while emitting incremental deltas, returning the
/// final accumulator for usage/finish/tool-call validation.
pub fn stream_deltas(
    transport: &dyn ChatTransport,
    request: &ChatRequest,
    sink: &mut dyn FnMut(StreamDelta) -> Result<(), LlmError>,
) -> Result<StreamAccumulator, LlmError> {
    let mut parser = SseParser::new();
    let mut accumulator = StreamAccumulator::new();
    let mut started = BTreeSet::new();
    let mut done = false;

    transport.stream(request, &mut |chunk| {
        if done {
            return Ok(());
        }
        for event in parser.feed(chunk) {
            match event {
                SseEvent::Data(data) => {
                    let chunk: ChatChunk = serde_json::from_str(&data).map_err(|error| {
                        LlmError::InvalidResponse(format!("invalid stream chunk: {error}"))
                    })?;
                    emit_chunk(&chunk, &mut started, &mut accumulator, sink)?;
                }
                SseEvent::Done => done = true,
                SseEvent::Comment(_) => {}
            }
            if done {
                break;
            }
        }
        Ok(())
    })?;

    if !done {
        for event in parser.finish() {
            if let SseEvent::Data(data) = event {
                let chunk: ChatChunk = serde_json::from_str(&data).map_err(|error| {
                    LlmError::InvalidResponse(format!("invalid stream chunk: {error}"))
                })?;
                emit_chunk(&chunk, &mut started, &mut accumulator, sink)?;
            }
        }
    }

    for (index, call) in accumulator.tool_calls() {
        if !started.contains(index) {
            sink(StreamDelta::ToolCallStart {
                index: *index,
                id: call.id.clone(),
                name: call.name.clone(),
            })?;
        }
        sink(StreamDelta::ToolCallEnd {
            index: *index,
            arguments: call.arguments.clone(),
        })?;
    }
    Ok(accumulator)
}

fn emit_chunk(
    chunk: &ChatChunk,
    started: &mut BTreeSet<usize>,
    accumulator: &mut StreamAccumulator,
    sink: &mut dyn FnMut(StreamDelta) -> Result<(), LlmError>,
) -> Result<(), LlmError> {
    for choice in &chunk.choices {
        if let Some(text) = &choice.delta.content {
            if !text.is_empty() {
                sink(StreamDelta::Text {
                    delta: text.clone(),
                })?;
            }
        }
        if let Some(calls) = &choice.delta.tool_calls {
            for delta in calls {
                if !started.contains(&delta.index) {
                    let name = delta
                        .function
                        .as_ref()
                        .and_then(|function| function.name.clone());
                    sink(StreamDelta::ToolCallStart {
                        index: delta.index,
                        id: delta.id.clone(),
                        name,
                    })?;
                    started.insert(delta.index);
                }
            }
        }
    }
    accumulator.apply_chunk(chunk);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockResponse, MockTransport};
    use crate::wire::Message;

    #[test]
    fn emits_token_level_text_and_tool_call_deltas() {
        let chunks = vec![
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n"
                .to_owned(),
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hel\"}}]}\n\n".to_owned(),
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"}}]}\n\n".to_owned(),
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"lookup\",\"arguments\":\"{\\\"city\\\":\"}}]}}]}\n\n"
                .to_owned(),
            "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"tool_calls\",\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Paris\\\"}\"}}]}}]}\n\n"
                .to_owned(),
            "data: [DONE]\n\n".to_owned(),
        ];
        let transport = MockTransport::new(vec![MockResponse::sse(chunks)]).with_streaming();
        let request = ChatRequest::new("auto/auto", vec![Message::user("hi")]);
        let mut deltas = Vec::new();
        let accumulator = stream_deltas(&transport, &request, &mut |delta| {
            deltas.push(delta);
            Ok(())
        })
        .expect("stream");

        assert_eq!(
            deltas,
            vec![
                StreamDelta::Text {
                    delta: "hel".to_owned()
                },
                StreamDelta::Text {
                    delta: "lo".to_owned()
                },
                StreamDelta::ToolCallStart {
                    index: 0,
                    id: Some("call_1".to_owned()),
                    name: Some("lookup".to_owned()),
                },
                StreamDelta::ToolCallEnd {
                    index: 0,
                    arguments: "{\"city\":\"Paris\"}".to_owned(),
                },
            ]
        );
        assert_eq!(accumulator.content(), "hello");
    }
}
