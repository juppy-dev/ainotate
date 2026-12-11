use ainotate::{
    geom::Rect,
    imaging::{PixelRect, recrop_images},
    recrop::{pixels_per_unit, to_pixels, to_units},
    store::note::Viewport,
};
use image::{GenericImageView, RgbaImage};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn page_notes_use_device_pixel_ratio() {
    let viewport = Viewport {
        width: 800,
        height: 600,
        dpr: 2.,
        scroll_x: 0.,
        scroll_y: 0.,
    };
    assert_eq!(
        pixels_per_unit(Some(&viewport), rect(0., 0., 10., 10.), (5, 5)),
        Some(2.)
    );
}

#[test]
fn other_notes_infer_scale_from_an_unscaled_crop() {
    // Capture rounds outward, so the ratio is close to, not exactly, the display scale.
    assert_eq!(
        pixels_per_unit(None, rect(0., 0., 20.3, 10.), (42, 20)),
        Some(2.)
    );
    assert_eq!(
        pixels_per_unit(None, rect(0., 0., 30., 10.), (30, 10)),
        Some(1.)
    );
    assert_eq!(
        pixels_per_unit(None, rect(0., 0., 2000., 100.), (1568, 78)),
        None
    );
}

#[test]
fn units_convert_to_clamped_pixels_and_back() {
    assert_eq!(
        to_pixels(rect(10.5, 20., 100., 50.), 2., (400, 300)),
        PixelRect {
            x: 21,
            y: 40,
            w: 200,
            h: 100
        }
    );
    assert_eq!(
        to_pixels(rect(190., 140., 50., 50.), 2., (400, 300)),
        PixelRect {
            x: 380,
            y: 280,
            w: 20,
            h: 20
        }
    );
    assert_eq!(
        to_pixels(rect(-5., -5., 1., 1.), 2., (400, 300)),
        PixelRect {
            x: 0,
            y: 0,
            w: 1,
            h: 1
        }
    );
    assert_eq!(
        to_units(
            PixelRect {
                x: 21,
                y: 40,
                w: 200,
                h: 100
            },
            2.
        ),
        rect(10.5, 20., 100., 50.)
    );
}

#[test]
fn recrop_images_cut_the_selection_and_outline_it_in_context() {
    let viewport = RgbaImage::new(400, 300);
    let (crop, context) = recrop_images(
        &viewport,
        PixelRect {
            x: 20,
            y: 30,
            w: 100,
            h: 50,
        },
    );
    let crop = image::load_from_memory(&crop).unwrap();
    let context = image::load_from_memory(&context).unwrap();
    assert_eq!(crop.dimensions(), (100, 50));
    assert_eq!(context.dimensions(), (400, 300));
    assert_eq!(context.get_pixel(20, 30).0, [10, 132, 255, 255]);
    assert_eq!(context.get_pixel(60, 55).0, [0, 0, 0, 0]);
}
