//! De ping-tab en de DNS-controle.

use crate::network::ping;
use crate::util::AbortableTask;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::time::{interval, Duration, MissedTickBehavior};

pub struct PingController {
    task: AbortableTask,
}

impl PingController {
    pub fn new() -> Self {
        Self {
            task: AbortableTask::new(),
        }
    }
}

#[tauri::command]
pub async fn ping_start(
    app: AppHandle,
    state: tauri::State<'_, Arc<PingController>>,
    target: String,
) -> Result<(), String> {
    let app_handle = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut tick = interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let t = target.clone();
            let result = tokio::task::spawn_blocking(move || ping::ping_once(&t, 1000))
                .await
                .unwrap_or_else(|e| ping::PingResult {
                    target: String::new(),
                    timestamp_ms: 0,
                    rtt_ms: None,
                    error: Some(crate::text::unexpected(e)),
                });
            if app_handle.emit("ping-result", result).is_err() {
                break;
            }
        }
    });
    state.task.replace(handle).await;
    Ok(())
}

#[tauri::command]
pub async fn dns_ping(target: String) -> Result<ping::PingResult, String> {
    tokio::task::spawn_blocking(move || ping::ping_once(&target, 800))
        .await
        .map_err(crate::text::unexpected)
}

#[tauri::command]
pub async fn ping_stop(state: tauri::State<'_, Arc<PingController>>) -> Result<(), String> {
    state.task.abort().await;
    Ok(())
}
