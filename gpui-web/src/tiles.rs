// The page's picture in squares. Only those that changed go to the graphics card again: a whole wide pane
// at every step of a scroll is more than it takes at 120 frames a second.
use std::sync::Arc;

use gpui_kit::{Bounds, Corners, Pixels, RenderImage, Window, point, px, size};

const SIDE: usize = 256;

#[derive(Default)]
pub struct Tiles {
    width: usize,
    height: usize,
    images: Vec<Arc<RenderImage>>,
    // Replaced, for the app to let go of.
    old: Vec<Arc<RenderImage>>,
    changed: bool,
    // Pixels sent for a frame, the most of late.
    load: f32,
}

impl Tiles {
    /// Takes a frame of `width` × `height` BGRA pixels, as RenderImage holds them.
    pub fn update(&mut self, width: usize, height: usize, pixels: &[u8]) {
        if (self.width, self.height) != (width, height) {
            self.old.append(&mut self.images);
            (self.width, self.height) = (width, height);
        }
        self.load *= 0.95;
        let mut sent = 0;
        let known = self.images.len();
        let corners = (0..height)
            .step_by(SIDE)
            .flat_map(|y| (0..width).step_by(SIDE).map(move |x| (x, y)));
        for (at, (x, y)) in corners.enumerate() {
            let (wide, high) = (SIDE.min(width - x), SIDE.min(height - y));
            let rows = (y..y + high).map(|row| &pixels[(row * width + x) * 4..][..wide * 4]);
            let before = self.images.get(at).and_then(|image| image.as_bytes(0));
            if before.is_some_and(|before| before.chunks_exact(wide * 4).eq(rows.clone())) {
                continue;
            }
            let mut bytes = Vec::with_capacity(wide * high * 4);
            rows.for_each(|row| bytes.extend_from_slice(row));
            let Some(buffer) = image::RgbaImage::from_raw(wide as u32, high as u32, bytes) else {
                return;
            };
            let image = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
            if at < known {
                self.old
                    .push(std::mem::replace(&mut self.images[at], image));
            } else {
                self.images.push(image);
            }
            self.changed = true;
            sent += wide * high;
        }
        self.load = self.load.max(sent as f32);
    }

    /// Frames a second Chromium is asked for: the screen's, less for a pane so large that copying it falls
    /// behind and stutters.
    pub fn rate(&self, screen: f32) -> i32 {
        // shortcut: measured on one middling card (RX 5700 XT); measure at run time if others stutter.
        const TAKEN: f32 = 480e6;
        const SENT: f32 = 320e6;
        let area = (self.width * self.height).max(1) as f32;
        let most = (TAKEN / area).min(SENT / self.load.max(1.)).max(30.);
        // In steps, so it does not change at every frame.
        if most < screen {
            (most / 10.) as i32 * 10
        } else {
            screen.round() as i32
        }
    }

    /// The squares replaced since the last call, None when nothing changed.
    pub fn take_old(&mut self) -> Option<Vec<Arc<RenderImage>>> {
        std::mem::take(&mut self.changed).then(|| std::mem::take(&mut self.old))
    }

    pub fn take_all(&mut self) -> Vec<Arc<RenderImage>> {
        self.old.append(&mut self.images);
        std::mem::take(&mut self.old)
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        let across = self.width.div_ceil(SIDE).max(1);
        for (at, image) in self.images.iter().enumerate() {
            let pixels = image.size(0);
            let corner = point(
                (at % across * SIDE) as f32 / scale,
                (at / across * SIDE) as f32 / scale,
            );
            let extent = size(
                px(pixels.width.0 as f32 / scale),
                px(pixels.height.0 as f32 / scale),
            );
            let place = Bounds::new(bounds.origin + corner.map(px), extent);
            // An error is a card without room; the next frame tries again.
            _ = window.paint_image(place, place, Corners::default(), image.clone(), 0, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tiles;

    #[test]
    fn asks_for_the_screens_rate_as_far_as_it_holds() {
        let rate = |width, height, load, screen| {
            Tiles {
                width,
                height,
                load,
                ..Default::default()
            }
            .rate(screen)
        };
        assert_eq!(rate(1000, 700, 700e3, 119.97), 120);
        assert_eq!(rate(2958, 1210, 1e6, 119.97), 120);
        assert_eq!(rate(2958, 1210, 3.58e6, 119.97), 80);
        assert_eq!(rate(4458, 1290, 1e6, 119.97), 80);
        assert_eq!(rate(4458, 1290, 5.75e6, 59.98), 50);
        assert_eq!(rate(5120, 2880, 14e6, 144.), 30);
    }

    #[test]
    fn renews_only_the_squares_that_changed() {
        let (width, height) = (600, 300);
        let mut pixels = vec![7u8; width * height * 4];
        let mut tiles = Tiles::default();
        tiles.update(width, height, &pixels);
        assert_eq!(tiles.images.len(), 6);
        assert_eq!(tiles.take_old().map(|old| old.len()), Some(0));

        tiles.update(width, height, &pixels);
        assert!(tiles.take_old().is_none());

        // The last pixel: bottom right, a square of 88 × 44.
        *pixels.last_mut().unwrap() = 9;
        let before = tiles.images.clone();
        tiles.update(width, height, &pixels);
        assert_eq!(tiles.take_old().map(|old| old.len()), Some(1));
        let same = tiles
            .images
            .iter()
            .zip(&before)
            .filter(|(a, b)| a.id == b.id)
            .count();
        assert_eq!(same, 5);
        assert_eq!(tiles.images[5].as_bytes(0).unwrap().len(), 88 * 44 * 4);
        assert_eq!(tiles.images[5].as_bytes(0).unwrap().last(), Some(&9));

        tiles.update(300, 300, &pixels[..300 * 300 * 4]);
        assert_eq!(tiles.images.len(), 4);
        assert_eq!(tiles.take_old().map(|old| old.len()), Some(6));
        assert_eq!(tiles.take_all().len(), 4);
    }
}
