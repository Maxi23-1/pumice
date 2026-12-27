//! Event forwarding with batching. A modded game can log thousands of lines per second; the
//! webview receives at most thirty messages per second whatever happens.

use pumice_core::base::events::Event;
use std::time::Duration;
use tauri::ipc::Channel;
use tokio::sync::broadcast::{Receiver, error::RecvError};

const FRAME: Duration = Duration::from_millis(33);

pub async fn forward(mut rx: Receiver<Event>, channel: Channel<Vec<Event>>) {
    loop {
        let mut batch = match rx.recv().await {
            Ok(e) => vec![e],
            Err(RecvError::Lagged(n)) => {
                tracing::debug!("the interface missed {n} events");
                continue;
            }
            Err(RecvError::Closed) => return,
        };
        // Give the burst that usually follows one frame to arrive.
        tokio::time::sleep(FRAME).await;
        while let Ok(e) = rx.try_recv() {
            push(&mut batch, e);
        }
        if channel.send(batch).is_err() {
            return;
        }
    }
}

/// Only the newest state of a running task matters.
fn push(batch: &mut Vec<Event>, e: Event) {
    if let Event::Task { task } = &e {
        let id = &task.id;
        if let Some(old) = batch.iter_mut().find(|x| matches!(x, Event::Task { task } if &task.id == id)) {
            *old = e;
            return;
        }
    }
    batch.push(e);
}
