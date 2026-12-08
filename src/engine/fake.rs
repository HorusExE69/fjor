//! Deterministic fake web engine for unit and headless GPUI tests.
//!
//! Records every [`RendererCommand`] sent by the UI, simulates navigation, title updates,
//! history traversal, ad-block filtering, and produces synthetic BGRA frames without
//! starting Servo or touching the network.

use std::collections::HashMap;
use std::path::PathBuf;

use fjor_protocol::{LoadPhase, PageId, RendererCommand, RendererEvent};

use crate::engine::{BgraFrame, EngineBackend};

#[derive(Debug, Default)]
struct FakePage {
    history: Vec<String>,
    cursor: usize,
    width: u32,
    height: u32,
    seq: u64,
}

/// Zero-network test double for [`EngineBackend`].
#[derive(Debug, Default)]
pub struct FakeEngine {
    pub commands: Vec<RendererCommand>,
    events: Vec<RendererEvent>,
    pages: HashMap<PageId, FakePage>,
    pub adblock_enabled: bool,
    pub blocked_domains: Vec<String>,
}

impl FakeEngine {
    /// Creates a ready fake engine.
    pub fn new() -> Self {
        Self {
            events: vec![RendererEvent::Ready {
                engine_name: "FakeEngine".into(),
            }],
            ..Self::default()
        }
    }

    /// Simulates a sub-resource request inside `page_id` to verify ad-block UI counters.
    pub fn simulate_subresource_request(&mut self, page_id: PageId, request_url: &str) {
        if self.adblock_enabled
            && self
                .blocked_domains
                .iter()
                .any(|domain| request_url.contains(domain))
        {
            self.events.push(RendererEvent::ResourceBlocked {
                page_id,
                url: request_url.to_string(),
            });
        }
    }

    fn emit_navigation(&mut self, page_id: PageId, url: String) {
        let title = format!("Page: {url}");
        let (can_go_back, can_go_forward, width, height, seq) = {
            let page = self.pages.entry(page_id).or_default();
            page.seq += 1;
            (
                page.cursor > 0,
                page.cursor + 1 < page.history.len(),
                page.width.max(16),
                page.height.max(16),
                page.seq,
            )
        };
        self.events.push(RendererEvent::LoadChanged {
            page_id,
            phase: LoadPhase::Started,
        });
        self.events.push(RendererEvent::UrlChanged {
            page_id,
            url: url.clone(),
        });
        self.events.push(RendererEvent::TitleChanged {
            page_id,
            title: Some(title),
        });
        self.events.push(RendererEvent::HistoryChanged {
            page_id,
            can_go_back,
            can_go_forward,
        });
        self.events.push(RendererEvent::LoadChanged {
            page_id,
            phase: LoadPhase::Complete,
        });
        self.events.push(RendererEvent::FrameReady {
            page_id,
            width,
            height,
            seq,
        });
    }
}

impl EngineBackend for FakeEngine {
    fn send(&mut self, command: RendererCommand) {
        self.commands.push(command.clone());
        match command {
            RendererCommand::CreatePage {
                page_id,
                url,
                width,
                height,
                ..
            } => {
                self.pages.insert(
                    page_id,
                    FakePage {
                        history: vec![url.clone()],
                        cursor: 0,
                        width,
                        height,
                        seq: 0,
                    },
                );
                self.emit_navigation(page_id, url);
            }
            RendererCommand::Navigate { page_id, url } => {
                let page = self.pages.entry(page_id).or_default();
                page.history.truncate(page.cursor + 1);
                page.history.push(url.clone());
                page.cursor = page.history.len() - 1;
                self.emit_navigation(page_id, url);
            }
            RendererCommand::GoBack { page_id } => {
                if let Some(page) = self.pages.get_mut(&page_id)
                    && page.cursor > 0
                {
                    page.cursor -= 1;
                    let url = page.history[page.cursor].clone();
                    self.emit_navigation(page_id, url);
                }
            }
            RendererCommand::GoForward { page_id } => {
                if let Some(page) = self.pages.get_mut(&page_id)
                    && page.cursor + 1 < page.history.len()
                {
                    page.cursor += 1;
                    let url = page.history[page.cursor].clone();
                    self.emit_navigation(page_id, url);
                }
            }
            RendererCommand::Resize {
                page_id,
                width,
                height,
                ..
            } => {
                if let Some(page) = self.pages.get_mut(&page_id) {
                    page.width = width;
                    page.height = height;
                    page.seq += 1;
                    let seq = page.seq;
                    self.events.push(RendererEvent::FrameReady {
                        page_id,
                        width: width.max(1),
                        height: height.max(1),
                        seq,
                    });
                }
            }
            RendererCommand::ClosePage { page_id } => {
                self.pages.remove(&page_id);
            }
            RendererCommand::UpdateAdblock {
                enabled,
                blocked_domains,
                ..
            } => {
                self.adblock_enabled = enabled;
                self.blocked_domains = blocked_domains;
            }
            _ => {}
        }
    }

    fn drain_events(&mut self) -> Vec<RendererEvent> {
        std::mem::take(&mut self.events)
    }

    fn read_frame(&self, _page_id: PageId, width: u32, height: u32) -> Option<BgraFrame> {
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        let mut bytes = Vec::with_capacity(pixel_count * 4);
        for _ in 0..pixel_count {
            // Solid slate BGRA pixel for headless test verification.
            bytes.extend_from_slice(&[0x28, 0x22, 0x1e, 0xff]);
        }
        Some(BgraFrame {
            width,
            height,
            bytes,
        })
    }

    fn frame_path_for(&self, page_id: PageId) -> PathBuf {
        PathBuf::from(format!("/fake/page-{page_id}.bgra"))
    }
}
