use ainotate::{app::overlay::geometry::*, geom::Rect};

const D: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: 1440.0,
    height: 900.0,
};
#[test]
fn tiny_drag_is_a_click() {
    assert!(drag_rect((100.0, 100.0), (102.0, 101.0), D).is_none());
}
#[test]
fn drag_is_normalized_and_clamped() {
    assert_eq!(
        drag_rect((500.0, 500.0), (-50.0, 1000.0), D).unwrap(),
        Rect {
            x: 0.0,
            y: 500.0,
            width: 500.0,
            height: 400.0
        }
    );
}
#[test]
fn preset_near_corner_stays_inside() {
    assert_eq!(
        preset_rect((1430.0, 890.0), PRESETS_PT[1], D),
        Rect {
            x: 800.0,
            y: 500.0,
            width: 640.0,
            height: 400.0
        }
    );
}
#[test]
fn preset_larger_than_display_shrinks() {
    let small = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 500.0,
    };
    assert_eq!(preset_rect((400.0, 250.0), PRESETS_PT[2], small), small);
}
#[test]
fn note_box_below_crop_or_flipped_above() {
    let crop = Rect {
        x: 24.0,
        y: 221.0,
        width: 150.0,
        height: 46.0,
    };
    assert_eq!(
        note_box_frame(crop, (300.0, 80.0), D),
        Rect {
            x: 24.0,
            y: 275.0,
            width: 300.0,
            height: 80.0
        }
    );
    let low = Rect {
        x: 24.0,
        y: 850.0,
        width: 150.0,
        height: 40.0,
    };
    assert_eq!(note_box_frame(low, (300.0, 80.0), D).y, 850.0 - 8.0 - 80.0);
}
#[test]
fn note_box_clamped_at_right_edge() {
    let crop = Rect {
        x: 1400.0,
        y: 100.0,
        width: 30.0,
        height: 30.0,
    };
    assert_eq!(note_box_frame(crop, (300.0, 80.0), D).x, 1140.0);
}
