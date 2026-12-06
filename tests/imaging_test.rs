use ainotate::imaging::*;
use image::{Rgba, RgbaImage};

#[test]
fn crop_clamps_to_bounds() {
    let img = RgbaImage::new(100, 50);
    let c = crop(
        &img,
        PixelRect {
            x: 80,
            y: 40,
            w: 50,
            h: 50,
        },
    );
    assert_eq!(c.dimensions(), (20, 10));
}

#[test]
fn crop_returns_one_pixel_for_outside_or_empty_selection() {
    let mut image = RgbaImage::new(4, 3);
    image.put_pixel(3, 2, Rgba([10, 20, 30, 255]));
    let rect = PixelRect {
        x: u32::MAX,
        y: u32::MAX,
        w: u32::MAX,
        h: 0,
    };

    let cropped = crop(&image, rect);
    assert_eq!(cropped.dimensions(), (1, 1));
    assert_eq!(cropped.get_pixel(0, 0), image.get_pixel(3, 2));
    assert_eq!(crop(&RgbaImage::new(0, 3), rect).dimensions(), (1, 1));
}

#[test]
fn fit_long_edge_downscales_only() {
    assert_eq!(
        fit_long_edge(&RgbaImage::new(4000, 1000), 1568).dimensions(),
        (1568, 392)
    );
    assert_eq!(
        fit_long_edge(&RgbaImage::new(800, 600), 1568).dimensions(),
        (800, 600)
    );
}
#[test]
fn outline_paints_edges_not_inside() {
    let mut img = RgbaImage::new(50, 50);
    outline(
        &mut img,
        PixelRect {
            x: 10,
            y: 10,
            w: 20,
            h: 20,
        },
        2,
        [255, 0, 0, 255],
    );
    assert_eq!(img.get_pixel(10, 10).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(20, 20).0, [0, 0, 0, 0]);
}

#[test]
fn outline_clips_large_rectangles_and_ignores_outside_selections() {
    let mut image = RgbaImage::new(5, 5);
    let color = [255, 0, 0, 255];
    let mut rect = PixelRect {
        x: u32::MAX,
        y: 1,
        w: u32::MAX,
        h: u32::MAX,
    };
    outline(&mut image, rect, 1, color);
    assert!(image.pixels().all(|pixel| pixel.0 == [0; 4]));

    rect.x = 1;
    outline(&mut image, rect, 1, color);
    assert_eq!(image.get_pixel(4, 4).0, color);
    assert_eq!(image.get_pixel(2, 2).0, [0; 4]);
}

#[test]
fn prepare_sizes() {
    let vp = RgbaImage::new(2560, 1546);
    let p = prepare(
        &vp,
        PixelRect {
            x: 48,
            y: 442,
            w: 300,
            h: 92,
        },
    );
    let dims = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgba8().dimensions();
    assert_eq!(dims(&p.crop_png), (300, 92));
    assert_eq!(dims(&p.context_png), (1568, 947));
    assert_eq!(dims(&p.viewport_png), (2560, 1546));
}

#[test]
fn prepare_marks_only_the_scaled_context() {
    let pixel = Rgba([10, 20, 30, 255]);
    let viewport = RgbaImage::from_pixel(3136, 40, pixel);
    let prepared = prepare(
        &viewport,
        PixelRect {
            x: 100,
            y: 10,
            w: 2000,
            h: 20,
        },
    );
    let decode = |png: &[u8]| image::load_from_memory(png).unwrap().to_rgba8();
    let crop = decode(&prepared.crop_png);
    let context = decode(&prepared.context_png);

    assert_eq!(crop.dimensions(), (MAX_AGENT_EDGE, 16));
    assert!(crop.pixels().all(|p| *p == pixel));
    assert_eq!(context.dimensions(), (MAX_AGENT_EDGE, 20));
    assert_eq!(context.get_pixel(50, 7).0, [10, 132, 255, 255]);
    assert_eq!(*context.get_pixel(53, 8), pixel);
    assert_eq!(decode(&prepared.viewport_png), viewport);
}
