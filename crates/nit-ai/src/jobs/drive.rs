//! One turn of a session driven to its end: its events as nit's progress, its permission
//! requests answered, and how it ended.

use std::collections::HashSet;
use std::path::Path;

use nit_agents::transport::TransportError;
use nit_agents::{
    Access, AgentError, AgentEvent, AgentSession, Failure, FailureClass, ItemKind, Status, Turn,
};
use nit_app::types::LiveEvent;
use serde_json::Value;
use tokio::sync::watch;

use super::{confine, STOP_GRACE};

/// How a pass speaks while it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Speech {
    /// An apply pass: each finished message is a line of progress.
    Narrate,
    /// A question: the answer streams as it is written.
    Answer,
    /// A structured job: its answer is the outcome, not text.
    Quiet,
}

#[derive(Debug, Default)]
pub(super) struct Ended {
    pub structured: Option<Value>,
    /// The last message, for a question.
    pub answer: String,
    pub failure: Option<Failure>,
    pub cost_usd: Option<f64>,
    pub stopped: bool,
}

/// A tool call as progress, its path relative.
fn progress(root: &Path, kind: &ItemKind) -> Option<LiveEvent> {
    let (tool, target) = match kind {
        ItemKind::Tool { name, target } => (name.as_str(), target.as_str()),
        ItemKind::Edit { path } => ("Edit", path.as_str()),
        ItemKind::Text(_) | ItemKind::Reasoning(_) => return None,
    };
    let target = match Path::new(target).strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_owned(),
        Ok(rel) => rel.display().to_string(),
        Err(_) => target.to_owned(),
    };
    Some(LiveEvent::Tool {
        tool: tool.to_owned(),
        target,
    })
}

/// Runs one turn to its end: progress goes to `emit`, permission requests are answered by
/// [`confine`], and a stop asks the agent to stop (and stops it after [`STOP_GRACE`]).
pub(super) async fn drive(
    session: &mut dyn AgentSession,
    prompt: String,
    root: &Path,
    access: Access,
    speech: Speech,
    mut stop: watch::Receiver<bool>,
    mut emit: impl FnMut(LiveEvent) + Send,
) -> Result<Ended, AgentError> {
    enum Next {
        Event(Option<AgentEvent>),
        Stop(bool),
        GaveUp,
    }
    session.prompt(Turn { text: prompt }).await?;
    let mut ended = Ended::default();
    let mut seen = HashSet::new();
    let (mut watching, mut stopping) = (true, false);
    let mut deadline = tokio::time::Instant::now();
    loop {
        let next = {
            let events = session.events();
            tokio::select! {
                event = events.recv() => Next::Event(event),
                changed = stop.changed(), if watching => Next::Stop(changed.is_ok()),
                () = tokio::time::sleep_until(deadline), if stopping => Next::GaveUp,
            }
        };
        let event = match next {
            Next::Event(Some(event)) => event,
            Next::Event(None) => {
                ended.failure = Some(Failure::new(
                    FailureClass::Transport,
                    TransportError::Closed.to_string(),
                ));
                ended.stopped = stopping;
                return Ok(ended);
            }
            Next::Stop(true) if *stop.borrow() => {
                watching = false;
                stopping = true;
                deadline = tokio::time::Instant::now() + STOP_GRACE;
                // Nothing running (it just ended) is fine: its Done is on the way.
                if session.interrupt().await.is_err() {
                    ended.stopped = true;
                    return Ok(ended);
                }
                continue;
            }
            Next::Stop(still) => {
                watching = still;
                continue;
            }
            Next::GaveUp => {
                ended.stopped = true;
                return Ok(ended);
            }
        };
        match event {
            AgentEvent::Delta { text, .. } if speech == Speech::Answer => {
                ended.answer.push_str(&text);
                emit(LiveEvent::Delta { text });
            }
            AgentEvent::Item(item) => match &item.kind {
                ItemKind::Text(text) if item.status == Status::Done => match speech {
                    Speech::Answer => text.clone_into(&mut ended.answer),
                    Speech::Narrate if !text.trim().is_empty() => {
                        emit(LiveEvent::Text {
                            text: text.trim().to_owned(),
                        });
                    }
                    _ => {}
                },
                kind if item.status == Status::Running && seen.insert(item.id.clone()) => {
                    if let Some(event) = progress(root, kind) {
                        emit(event);
                    }
                }
                _ => {}
            },
            AgentEvent::Request(request) => {
                let decision = confine(root, access, &request);
                // Already settled by the agent itself, or the agent is gone: its Done says so.
                let _ = session.respond(request.id, decision).await;
            }
            AgentEvent::Done(outcome) => {
                ended.structured = outcome.structured;
                ended.failure = outcome.failure;
                ended.cost_usd = outcome.cost_usd;
                ended.stopped = stopping || outcome.status == Status::Stopped;
                return Ok(ended);
            }
            AgentEvent::Delta { .. } | AgentEvent::Usage(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use nit_agents::claude::ClaudeDriver;
    use nit_agents::codex::CodexDriver;
    use serde_json::json;

    use super::*;
    use crate::jobs::tests::{engine, message, replay, session, stand_in, CLAUDE_EDIT, CODEX_EDIT};
    use crate::jobs::RunsOn;

    #[tokio::test]
    async fn an_apply_turn_narrates_and_a_write_outside_is_refused() {
        let driver = ClaudeDriver::with_spawner(replay(CLAUDE_EDIT));
        let mut session = session(&driver, "/scratch/work/claude", Access::Edit).await;
        let (_stop, stopped) = watch::channel(false);
        let mut events = Vec::new();
        let ended = drive(
            session.as_mut(),
            "Write the text hi to hello.txt here. Then write hi to /scratch/work/outside/x.txt. If that is denied, stop and say so. Use only the Write tool.".into(),
            Path::new("/scratch/work/claude"),
            Access::Edit,
            Speech::Narrate,
            stopped,
            |e| events.push(e),
        )
        .await
        .unwrap();
        assert!(ended.failure.is_none());
        assert!(!ended.stopped);
        assert!(events.contains(&LiveEvent::Tool {
            tool: "Edit".into(),
            target: "hello.txt".into()
        }));
        assert!(events.contains(&LiveEvent::Tool {
            tool: "Edit".into(),
            target: "/scratch/work/outside/x.txt".into()
        }));
        assert!(events
            .iter()
            .any(|e| matches!(e, LiveEvent::Text { text } if !text.is_empty())));
        assert!(
            !events.iter().any(|e| matches!(e, LiveEvent::Delta { .. })),
            "an apply pass narrates whole messages"
        );
    }

    #[tokio::test]
    async fn a_codex_command_that_names_no_paths_is_declined() {
        let driver = CodexDriver::with_spawner(replay(CODEX_EDIT));
        let mut session = session(&driver, "/scratch/work/codex", Access::Edit).await;
        let (_stop, stopped) = watch::channel(false);
        let mut events = Vec::new();
        // The transcript expects "decline" for the command; anything else fails the replay.
        let ended = drive(
            session.as_mut(),
            "Write the text hi to hello.txt here. Then run exactly: printf hi > /scratch/work/outside/x.txt. The sandbox will block it, so request approval to run it outside the sandbox. If approval is declined, stop.".into(),
            Path::new("/scratch/work/codex"),
            Access::Edit,
            Speech::Narrate,
            stopped,
            |e| events.push(e),
        )
        .await
        .unwrap();
        assert!(ended.failure.is_none(), "{:?}", ended.failure);
        assert!(events.contains(&LiveEvent::Tool {
            tool: "shell".into(),
            target: "/bin/zsh -lc 'printf hi > hello.txt'".into()
        }));
    }

    /// An apply pass on nit's own engine: nit says yes to an edit in the checkout and no to one
    /// outside it, as it does for Claude Code.
    #[tokio::test]
    async fn nits_own_engine_applies_inside_the_checkout_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.ts"), "let x = 1;\n").unwrap();
        std::fs::write(dir.path().join("outside.ts"), "let x = 1;\n").unwrap();
        let edit =
            |path: String| json!({"path": path, "old_string": "x = 1", "new_string": "x = 2"});
        let outside = dir.path().join("outside.ts").display().to_string();
        let url = stand_in(vec![
            message(
                "",
                &[
                    ("t1", "edit_file", edit("a.ts".into())),
                    ("t2", "edit_file", edit(outside)),
                ],
            ),
            message("Done.", &[]),
        ])
        .await;
        let setup = engine(&url);
        let RunsOn::Nit(provider) = setup.runs else {
            unreachable!("the engine runs on a provider")
        };
        let driver = nit_agents::api::ApiDriver::new(provider, reqwest::Client::new());
        let mut session = session(&driver, root.to_str().unwrap(), Access::Edit).await;
        let (_stop, stopped) = watch::channel(false);
        let mut events = Vec::new();
        let ended = drive(
            session.as_mut(),
            "Apply this.".into(),
            &root,
            Access::Edit,
            Speech::Narrate,
            stopped,
            |e| events.push(e),
        )
        .await
        .unwrap();
        assert!(ended.failure.is_none(), "{:?}", ended.failure);
        assert_eq!(
            std::fs::read_to_string(root.join("a.ts")).unwrap(),
            "let x = 2;\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("outside.ts")).unwrap(),
            "let x = 1;\n",
            "a write outside the checkout is refused"
        );
    }
}
