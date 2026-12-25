use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use reqwest::Client;

const MAX_CACHED_THUMBNAILS: usize = 500;

enum ThumbState {
    Loading,
    Loaded(TextureHandle),
    Failed,
}

pub struct ThumbnailManager {
    states: HashMap<i32, ThumbState>,
    order: VecDeque<i32>,
    inflight: HashSet<i32>,
    tx: Sender<(i32, Option<ColorImage>)>,
    rx: Receiver<(i32, Option<ColorImage>)>,
    http: Client,
}

impl ThumbnailManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let http = Client::builder()
            .user_agent("BeatmapLibraryRecovery/3.0")
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            states: HashMap::new(),
            order: VecDeque::new(),
            inflight: HashSet::new(),
            tx,
            rx,
            http,
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((set_id, maybe_img)) = self.rx.try_recv() {
            self.inflight.remove(&set_id);
            match maybe_img {
                Some(img) => {
                    let tex = ctx.load_texture(
                        format!("cover_{set_id}"),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.states.insert(set_id, ThumbState::Loaded(tex));
                    self.order.push_back(set_id);
                    while self.order.len() > MAX_CACHED_THUMBNAILS {
                        if let Some(oldest) = self.order.pop_front() {
                            self.states.remove(&oldest);
                        }
                    }
                }
                None => {
                    self.states.insert(set_id, ThumbState::Failed);
                }
            }
        }
    }

    pub fn get_or_request(
        &mut self,
        set_id: i32,
        rt: &tokio::runtime::Runtime,
        ctx: &Context,
    ) -> Option<&TextureHandle> {
        if set_id <= 0 {
            return None;
        }
        if !self.states.contains_key(&set_id) && self.inflight.len() < 16 {
            self.states.insert(set_id, ThumbState::Loading);
            self.inflight.insert(set_id);
            let tx = self.tx.clone();
            let http = self.http.clone();
            let ctx_clone = ctx.clone();
            rt.spawn(async move {
                let url = format!("https://assets.ppy.sh/beatmaps/{set_id}/covers/list@2x.jpg");
                let img = match http.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                        Ok(bytes) => image::load_from_memory(&bytes).ok().map(|dyn_img| {
                            let rgba = dyn_img.to_rgba8();
                            let size = [rgba.width() as usize, rgba.height() as usize];
                            ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
                        }),
                        Err(_) => None,
                    },
                    _ => None,
                };
                let _ = tx.send((set_id, img));
                ctx_clone.request_repaint();
            });
        }
        match self.states.get(&set_id) {
            Some(ThumbState::Loaded(tex)) => Some(tex),
            _ => None,
        }
    }
}
