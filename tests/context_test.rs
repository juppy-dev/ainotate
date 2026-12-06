use ainotate::{chrome::context::*, geom::Rect, store::note::Source};
use std::path::Path;

fn spike() -> WindowMetrics {
    WindowMetrics {
        screen_x: 80.0,
        screen_y: 60.0,
        outer_w: 1280.0,
        outer_h: 860.0,
        inner_w: 1280.0,
        inner_h: 773.0,
        dpr: 2.0,
        scroll_x: 0.0,
        scroll_y: 0.0,
        visible: true,
        color_scheme: "light".into(),
        reduced_motion: false,
        url: "http://x/".into(),
    }
}

#[test]
fn viewport_origin_matches_spike() {
    let m = spike();
    assert_eq!(m.viewport_origin(), (80.0, 147.0));
    let (x, y) = m.screen_to_viewport((138.88, 283.94)).unwrap();
    assert!((x - 58.88).abs() < 0.01 && (y - 136.94).abs() < 0.01);
    assert!(m.screen_to_viewport((100.0, 100.0)).is_none());
    assert!(m.screen_to_viewport((1365.0, 300.0)).is_none());
}
#[test]
fn right_docked_devtools_keeps_left_origin() {
    let m = WindowMetrics {
        inner_w: 900.0,
        ..spike()
    };
    assert_eq!(m.viewport_origin().0, 80.0);
    assert!(m.screen_to_viewport((80.0 + 950.0, 300.0)).is_none());
}
#[test]
fn page_for_window_ignores_non_page_windows() {
    let a = spike();
    let hidden = WindowMetrics {
        visible: false,
        ..spike()
    };
    let pages = vec![("H".to_string(), hidden), ("A".to_string(), a.clone())];
    assert_eq!(
        page_for_window(&pages, a.window_rect()).as_deref(),
        Some("A")
    );
    let devtools = Rect {
        x: 1400.0,
        y: 60.0,
        width: 600.0,
        height: 800.0,
    };
    assert_eq!(page_for_window(&pages, devtools), None);
}
#[test]
fn relativize_source_inside_and_outside_root() {
    for (input, expected) in [
        ("/proj/src/a.astro", "src/a.astro"),
        ("/other/b.astro", "/other/b.astro"),
    ] {
        let source = Source {
            file: input.into(),
            line: Some(42),
            column: Some(5),
            component: Some("Hero".into()),
        };
        let result = relativize_source(source, Path::new("/proj"));
        assert_eq!(result.file, expected);
        assert_eq!(result.line, Some(42));
    }
}
