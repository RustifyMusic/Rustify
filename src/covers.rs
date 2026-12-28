//! Cover images. One thread downloads and shrinks them; the UI keeps a bounded set of textures.
use crate::api;
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, channel},
};

/// More than fit on one screen, few enough to keep memory flat while scrolling.
const KEEP: usize = 160;
/// Requests older than this many are dropped, so fast scrolling does not build a backlog.
const QUEUE: usize = 40;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

type Key = (Box<str>, u32);

enum Loaded {
    Image(ColorImage, Color32),
    Failed,
    /// Never started; may be requested again.
    Dropped,
}

enum State {
    Loading,
    Ready(TextureHandle, Color32),
    Failed,
}

pub struct Covers {
    slots: HashMap<Key, (State, u64)>,
    requests: Sender<Key>,
    results: Receiver<(Key, Loaded)>,
    frame: u64,
}

impl Covers {
    pub fn new(ctx: &Context) -> Self {
        let (requests, rx) = channel::<Key>();
        let (tx, results) = channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("covers".into())
            .spawn(move || work(&rx, &tx, &ctx))
            .expect("the cover thread can start");
        Self { slots: HashMap::new(), requests, results, frame: 0 }
    }

    /// Call once per frame, before drawing.
    pub fn begin_frame(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok((key, loaded)) = self.results.try_recv() {
            let state = match loaded {
                Loaded::Image(image, tint) => {
                    State::Ready(ctx.load_texture("cover", image, TextureOptions::LINEAR), tint)
                }
                Loaded::Failed => State::Failed,
                Loaded::Dropped => {
                    self.slots.remove(&key);
                    continue;
                }
            };
            self.slots.insert(key, (state, self.frame));
        }
        if self.slots.len() > KEEP {
            let mut ages: Vec<u64> = self.slots.values().map(|(_, used)| *used).collect();
            ages.sort_unstable();
            // Whatever the previous frame showed stays.
            let oldest = ages[ages.len() - KEEP].min(self.frame - 1);
            self.slots
                .retain(|_, (state, used)| *used >= oldest || matches!(state, State::Loading));
        }
    }

    /// The cover at `points` wide and its average colour, once loaded.
    pub fn get(
        &mut self,
        ctx: &Context,
        url: &str,
        points: f32,
    ) -> Option<(&TextureHandle, Color32)> {
        if url.is_empty() {
            return None;
        }
        let pixels = (points * ctx.pixels_per_point()).round() as u32;
        let key: Key = (url.into(), pixels);
        let requests = &self.requests;
        let slot = self.slots.entry(key).or_insert_with_key(|key| {
            let _ = requests.send(key.clone());
            (State::Loading, 0)
        });
        slot.1 = self.frame;
        match &slot.0 {
            State::Ready(texture, tint) => Some((texture, *tint)),
            _ => None,
        }
    }
}

fn work(requests: &Receiver<Key>, results: &Sender<(Key, Loaded)>, ctx: &Context) {
    let agent = api::agent();
    let mut queue = Vec::new();
    loop {
        if queue.is_empty() {
            match requests.recv() {
                Ok(key) => queue.push(key),
                Err(_) => return,
            }
        }
        queue.extend(requests.try_iter());
        for key in queue.drain(..queue.len().saturating_sub(QUEUE)) {
            let _ = results.send((key, Loaded::Dropped));
        }
        // Newest first: that is what the user is looking at.
        let Some(key) = queue.pop() else { continue };
        let loaded = load(&agent, &key).map_or(Loaded::Failed, |(i, c)| Loaded::Image(i, c));
        if results.send((key, loaded)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(agent: &ureq::Agent, (url, size): &Key) -> Option<(ColorImage, Color32)> {
    let size = (*size).clamp(1, 1024);
    let image = if let Some(seed) = url.strip_prefix("demo:") {
        demo(seed.parse().ok()?)
    } else {
        if !url.starts_with("https://") {
            return None;
        }
        let mut res = agent.get(&**url).call().ok()?;
        if res.status().as_u16() != 200 {
            return None;
        }
        let bytes = res.body_mut().with_config().limit(MAX_BYTES).read_to_vec().ok()?;
        image::load_from_memory(&bytes).ok()?.into_rgb8()
    };
    let small = image::DynamicImage::ImageRgb8(image)
        .resize_to_fill(size, size, image::imageops::FilterType::Triangle)
        .into_rgb8();
    let mut sum = [0u64; 3];
    for p in small.pixels() {
        for (total, value) in sum.iter_mut().zip(p.0) {
            *total += u64::from(value);
        }
    }
    let count = u64::from(size) * u64::from(size);
    let [r, g, b] = sum.map(|total| (total / count) as u8);
    let side = size as usize;
    Some((ColorImage::from_rgb([side, side], small.as_raw()), Color32::from_rgb(r, g, b)))
}

/// An invented cover, so that the demo never needs the network.
fn demo(seed: u32) -> image::RgbImage {
    let channel = |shift: u32| (seed.wrapping_mul(2_654_435_761) >> shift) as u8 / 2 + 70;
    let (r, g, b) = (channel(8), channel(16), channel(24));
    image::RgbImage::from_fn(64, 64, |x, y| {
        let shade = |c: u8| (u32::from(c) * (150 - x - y / 2) / 150) as u8;
        image::Rgb([shade(r), shade(g), shade(b)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_covers_and_refuses_unencrypted_addresses() {
        let agent = api::agent();
        let (image, _) = load(&agent, &("demo:3".into(), 40)).unwrap();
        assert_eq!(image.resolution(), [40, 40]);
        assert!(load(&agent, &("http://127.0.0.1/x.jpg".into(), 40)).is_none());
    }

    #[test]
    fn the_cache_stays_bounded() {
        let ctx = Context::default();
        let mut covers = Covers::new(&ctx);
        for i in 0..KEEP * 3 {
            covers.begin_frame(&ctx);
            covers.get(&ctx, &format!("demo:{i}"), 40.0);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in 0..100 {
            covers.begin_frame(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(covers.slots.len() <= KEEP + QUEUE, "{}", covers.slots.len());
    }
}
