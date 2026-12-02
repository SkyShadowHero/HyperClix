//! Session lifecycle, MiShare receive loop, and resource teardown.

use super::{DaemonState, HyperClixDaemon, ReceiveSettings, SessionResources};
use hyperclix_core::{
    Session, SessionEvent,
    mishare::{MiShare, TransferEvent, TransferTask},
};
use hyperclix_ipc::SessionSummary;
use std::time::Duration;
use tokio::{
    sync::{Mutex, watch},
    task::AbortHandle,
};

impl HyperClixDaemon {
    pub(crate) async fn attach_session(
        &self,
        session: Session,
        device_name: String,
        cancelled: Option<&watch::Receiver<bool>>,
        connect_seq: Option<u64>,
    ) -> anyhow::Result<SessionSummary> {
        let prev_resources = {
            let mut st = self.state.lock().await;
            if is_connect_cancelled(cancelled, connect_seq, st.connect_seq) {
                drop(st);
                let _ = session.close().await;
                return Err(anyhow::anyhow!("connection cancelled"));
            }
            st.take_session_if(None)
        };
        if let Some(resources) = prev_resources {
            Self::close_session_resources(resources).await;
        }

        let rejected = {
            let mut st = self.state.lock().await;
            if is_connect_cancelled(cancelled, connect_seq, st.connect_seq) {
                Some(session)
            } else {
                st.session_id = st.session_id.wrapping_add(1);
                let watcher = self.spawn_session_watcher(&session, st.session_id);
                let (recv_stop, recv_stopped) = watch::channel(false);
                self.spawn_mishare_receiver(
                    session.clone(),
                    device_name.clone(),
                    st.receive.subscribe(),
                    recv_stopped,
                );
                st.session = Some(session);
                st.device_name = device_name;
                st.receiver_stop = Some(recv_stop);
                st.session_watcher = Some(watcher);
                None
            }
        };
        if let Some(session) = rejected {
            let _ = session.close().await;
            return Err(anyhow::anyhow!("connection cancelled"));
        }
        let summary = self.build_session_summary().await;
        self.emit_session_state().await;
        Ok(summary)
    }

    fn spawn_session_watcher(&self, session: &Session, my_session_id: u64) -> AbortHandle {
        let daemon = self.clone();
        let mut events = session.events();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(SessionEvent::State(_)) => daemon.emit_session_state().await,
                    Ok(SessionEvent::Phase(phase)) => daemon.emit_phase(&phase).await,
                    Ok(SessionEvent::Disconnected(reason)) => {
                        if daemon.state.lock().await.session_id == my_session_id {
                            daemon
                                .emit_error(&format!("session disconnected: {reason}"))
                                .await;
                            let d = daemon.clone();
                            tokio::spawn(async move {
                                d.teardown_session_if(Some(my_session_id)).await;
                            });
                        }
                        break;
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
        .abort_handle()
    }

    fn spawn_mishare_receiver(
        &self,
        session: Session,
        device_name: String,
        mut receive_rx: watch::Receiver<ReceiveSettings>,
        mut stop_rx: watch::Receiver<bool>,
    ) {
        let daemon = self.clone();
        tokio::spawn(async move {
            let mut events = session.events();
            while !*stop_rx.borrow()
                && daemon
                    .run_one_receive(
                        &session,
                        &device_name,
                        &mut receive_rx,
                        &mut stop_rx,
                        &mut events,
                    )
                    .await
            {}
        });
    }

    async fn run_one_receive(
        &self,
        session: &Session,
        device_name: &str,
        receive_rx: &mut watch::Receiver<ReceiveSettings>,
        stop_rx: &mut watch::Receiver<bool>,
        events: &mut tokio::sync::broadcast::Receiver<SessionEvent>,
    ) -> bool {
        let settings = receive_rx.borrow_and_update().clone();
        let received_base_dir = settings.dir.clone();
        let _ = tokio::fs::create_dir_all(&settings.dir).await;
        let transfer = MiShare::new(session.clone(), device_name.to_owned())
            .receive_files_with_mode(settings.dir, settings.flat);
        let mut fwd = self.spawn_transfer_forwarder(&transfer);

        let final_state = loop {
            tokio::select! {
                _ = stop_rx.changed() => {
                    cancel_transfer_and_abort(&transfer, &fwd).await;
                    return false;
                }
                Ok(()) = receive_rx.changed() => {
                    if matches!(
                        transfer.state(),
                        TransferEvent::WaitingForIncoming | TransferEvent::Preparing
                    ) {
                        cancel_transfer_and_abort(&transfer, &fwd).await;
                        return true;
                    }
                }
                ev = events.recv() => match ev {
                    Ok(SessionEvent::Disconnected(_))
                    | Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        cancel_transfer_and_abort(&transfer, &fwd).await;
                        return false;
                    }
                    _ => {}
                },
                _ = transfer.wait() => break transfer.state(),
            }
        };
        drop(transfer);

        let emitted_terminal =
            match tokio::time::timeout(Duration::from_millis(500), &mut fwd).await {
                Ok(Ok(emitted)) => emitted,
                Ok(Err(_)) => false,
                Err(_) => {
                    fwd.abort();
                    false
                }
            };
        if !emitted_terminal
            && is_terminal_transfer(&final_state)
            && let Ok(json) = serde_json::to_string(&final_state)
            && let Some(em) = self.emitter()
        {
            let _ = HyperClixDaemon::transfer_event(&em, &json).await;
        }
        if let TransferEvent::Complete(summary) = final_state {
            let (enabled, locale) = {
                let st = self.state.lock().await;
                (st.notify_on_receive, st.language.clone())
            };
            if enabled {
                crate::notify::spawn_files_received(
                    self.bus.clone(),
                    locale,
                    summary,
                    received_base_dir,
                );
            }
        } else if matches!(final_state, TransferEvent::Failed(_)) {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        true
    }

    fn spawn_transfer_forwarder(&self, transfer: &TransferTask) -> tokio::task::JoinHandle<bool> {
        let mut t_events = transfer.subscribe();
        let daemon = self.clone();
        tokio::spawn(async move {
            loop {
                match t_events.recv().await {
                    Ok(ev) => {
                        let terminal = is_terminal_transfer(&ev);
                        if let Ok(json) = serde_json::to_string(&ev)
                            && let Some(em) = daemon.emitter()
                        {
                            let _ = HyperClixDaemon::transfer_event(&em, &json).await;
                        }
                        if terminal {
                            return true;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return false,
                }
            }
        })
    }

    pub(crate) async fn teardown_state_if(
        state: &Mutex<DaemonState>,
        expected_id: Option<u64>,
    ) -> bool {
        let Some(resources) = state.lock().await.take_session_if(expected_id) else {
            return false;
        };
        Self::close_session_resources(resources).await;
        true
    }

    async fn close_session_resources(resources: SessionResources) {
        let SessionResources {
            session,
            clipboard,
            clipboard_bridge,
            relay,
            screens,
            cameras,
        } = resources;
        if let Some(bridge) = clipboard_bridge {
            bridge.stop().await;
        }
        for (_, mut active) in screens {
            active.audio_task.abort();
            active.watcher_task.abort();
            if let Some(bridge) = active.bridge.take() {
                let _ = bridge.close().await;
            }
            let _ = active.screen.close().await;
        }
        for (_, mut active) in cameras {
            active.watcher_task.abort();
            if let Some(bridge) = active.bridge.take() {
                let _ = bridge.close().await;
            }
            let _ = active.preview.close().await;
        }
        if let Some(clip) = clipboard {
            let _ = clip.close().await;
        }
        if let Some(relay) = relay {
            relay.close().await;
        }
        if let Some(session) = session {
            let _ = session.close().await;
        }
    }

    pub(crate) async fn teardown_session_if(&self, expected_id: Option<u64>) {
        if Self::teardown_state_if(&self.state, expected_id).await {
            self.emit_session_state().await;
        }
    }
}

fn is_connect_cancelled(
    cancelled: Option<&watch::Receiver<bool>>,
    connect_seq: Option<u64>,
    current_seq: u64,
) -> bool {
    cancelled.is_some_and(|c| *c.borrow()) || connect_seq.is_some_and(|seq| current_seq != seq)
}

fn is_terminal_transfer(ev: &TransferEvent) -> bool {
    matches!(
        ev,
        TransferEvent::Complete(_) | TransferEvent::Cancelled | TransferEvent::Failed(_)
    )
}

async fn cancel_transfer_and_abort(
    transfer: &TransferTask,
    fwd: &tokio::task::JoinHandle<bool>,
) {
    transfer.cancel();
    let _ = transfer.wait().await;
    fwd.abort();
}
