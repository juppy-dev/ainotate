use ainotate::capture::Capturer;
use std::time::Instant;

#[test]
#[ignore = "requires existing Screen Recording access for the test host"]
fn capture_display_under_point() {
    assert!(
        objc2_core_graphics::CGPreflightScreenCaptureAccess(),
        "The test host has no Screen Recording permission."
    );
    let capture = Capturer::prefetch().unwrap();
    for _ in 0..5 {
        let start = Instant::now();
        let frame = capture.display_at((10., 10.)).unwrap();
        let duration = start.elapsed();
        let image = frame.to_rgba();
        assert_eq!(
            image.dimensions(),
            (
                (frame.bounds_pt.width * frame.scale).round() as u32,
                (frame.bounds_pt.height * frame.scale).round() as u32
            )
        );
        eprintln!("capture_ms={:.2}", duration.as_secs_f64() * 1000.);
    }
}
