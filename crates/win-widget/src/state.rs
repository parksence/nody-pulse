#![cfg(windows)]

use nody_pulse_core::config::AppConfig;
use nody_pulse_core::model::NodeSnapshot;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveNode {
    Local,
    Remote,
}

#[derive(Debug, Clone)]
pub enum WorkerCommand {
    ForceRefresh,
    LoadModel { node: ActiveNode, model: String },
    UnloadModel { node: ActiveNode },
    ToggleOllama { node: ActiveNode },
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct SharedSnapshots {
    pub local: NodeSnapshot,
    pub remote: Option<NodeSnapshot>,
    pub has_remote: bool,
}

impl SharedSnapshots {
    pub fn node(&self, which: ActiveNode) -> &NodeSnapshot {
        match which {
            ActiveNode::Local => &self.local,
            ActiveNode::Remote => self.remote.as_ref().unwrap_or(&self.local),
        }
    }
}

pub struct AppShared {
    pub config: AppConfig,
    pub snapshots: RwLock<SharedSnapshots>,
    pub visible: AtomicBool,
    pub session_locked: AtomicBool,
    pub cmd_tx: Sender<WorkerCommand>,
}

impl AppShared {
    pub fn new(config: AppConfig, cmd_tx: Sender<WorkerCommand>) -> Arc<Self> {
        let has_remote = config
            .remote_agent_url
            .as_ref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let remote = if has_remote {
            Some(NodeSnapshot::remote_default(&config.remote_node_name))
        } else {
            None
        };
        Arc::new(Self {
            config,
            snapshots: RwLock::new(SharedSnapshots {
                local: NodeSnapshot::local_default(),
                remote,
                has_remote,
            }),
            visible: AtomicBool::new(true),
            session_locked: AtomicBool::new(false),
            cmd_tx,
        })
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    pub fn is_locked(&self) -> bool {
        self.session_locked.load(Ordering::Relaxed)
    }
}
