//! A touch pan released while moving carries on as a fling, which glides to a
//! stop; a pan held still before release doesn't fling.

use std::time::{Duration, Instant};

use blitz_test_harness::Harness;

fn page() -> Harness {
    Harness::from_html(r#"<html><body style="margin:0; height:20000px"></body></html>"#)
}

/// Pan upwards by `step` px every 8 ms for `steps` moves, then wait `pause` and lift.
fn pan(h: &mut Harness, step: f32, steps: u32, pause: Duration) {
    let (x, mut y) = (100.0, 500.0);
    h.touch_down(0, x, y);
    for _ in 0..steps {
        std::thread::sleep(Duration::from_millis(8));
        y -= step;
        h.touch_move(0, x, y);
    }
    std::thread::sleep(pause);
    h.touch_up(0, x, y);
}

/// Pump frames until the scroll offset stops changing; returns it and how long that took.
fn settle(h: &mut Harness) -> (f64, Duration) {
    let start = Instant::now();
    let mut last = h.base().viewport_scroll().y;
    let mut still = 0;
    while still < 10 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(8));
        h.pump();
        let y = h.base().viewport_scroll().y;
        if y == last {
            still += 1
        } else {
            still = 0
        }
        last = y;
    }
    (last, start.elapsed())
}

#[test]
fn a_released_pan_flings_and_glides_to_a_stop() {
    let mut h = page();
    pan(&mut h, 8.0, 12, Duration::ZERO); // 1000 px/s
    let panned = h.base().viewport_scroll().y;
    assert!(panned >= 80.0, "the pan scrolled {panned}");
    let (end, took) = settle(&mut h);
    let flung = end - panned;
    // Android's curve at 1000 px/s on a scale-1 screen: about 190 px over 0.5 s
    assert!((120.0..300.0).contains(&flung), "flung {flung} px");
    assert!(took < Duration::from_millis(1500), "took {took:?}");
}

#[test]
fn a_pan_held_still_before_release_does_not_fling() {
    let mut h = page();
    pan(&mut h, 8.0, 12, Duration::from_millis(80));
    let panned = h.base().viewport_scroll().y;
    let (end, _) = settle(&mut h);
    assert_eq!(end, panned);
}

/// As on a phone while a frame is drawn: moves arrive in bursts, handled together.
#[test]
fn a_pan_whose_moves_arrive_in_bursts_still_flings() {
    let mut h = page();
    let (x, mut y) = (100.0, 500.0);
    h.touch_down(0, x, y);
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(17));
        for _ in 0..3 {
            y -= 6.0;
            h.dispatch(blitz_traits::events::UiEvent::PointerMove(
                blitz_test_harness::touch_pointer_event(0, x, y),
            ));
        }
        h.pump();
    }
    h.dispatch(blitz_traits::events::UiEvent::PointerUp(
        blitz_test_harness::touch_pointer_event(0, x, y),
    ));
    h.pump();
    let panned = h.base().viewport_scroll().y;
    let (end, _) = settle(&mut h);
    assert!(end - panned > 50.0, "flung {} px", end - panned);
}
