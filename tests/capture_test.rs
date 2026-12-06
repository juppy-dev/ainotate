use ainotate::{capture::DisplayFrame, geom::Rect, imaging::PixelRect};

#[test]
fn pixel_rect_scales_and_rounds_outward() {
    let frame = DisplayFrame::test_frame(
        Rect {
            x: 0.,
            y: 0.,
            width: 2056.,
            height: 1329.,
        },
        2.,
    );
    assert_eq!(
        frame.pixel_rect(Rect {
            x: 10.5,
            y: 20.,
            width: 100.,
            height: 50.
        }),
        PixelRect {
            x: 21,
            y: 40,
            w: 200,
            h: 100
        }
    );
    assert_eq!(
        frame.pixel_rect(Rect {
            x: 2000.,
            y: 1300.,
            width: 200.,
            height: 200.
        }),
        PixelRect {
            x: 4000,
            y: 2600,
            w: 112,
            h: 58
        }
    );
    let left = DisplayFrame::test_frame(
        Rect {
            x: -800.,
            y: 10.,
            width: 800.,
            height: 600.,
        },
        2.,
    );
    assert_eq!(
        left.pixel_rect(Rect {
            x: -799.75,
            y: 10.1,
            width: 4.,
            height: 4.
        }),
        PixelRect {
            x: 0,
            y: 0,
            w: 9,
            h: 9
        }
    );
}
