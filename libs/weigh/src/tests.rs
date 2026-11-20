//! Host tests; see the README for the command.

use super::*;

const CFG: Config = Config {
    cal_mass_g: 77,
    decimals: 1,
    zero_track_mg: 500.0,
    avg_samples: 16,
    raw_min: -0x80_0000,
    raw_max: 0x7F_FFFF,
    boot_skip: 10,
    message_ms: 1500,
};

fn feed<const N: usize>(s: &mut Scale<N>, raw: i32, n: usize) -> Option<f32> {
    let mut out = None;
    for _ in 0..n {
        out = out.or(s.on_sample(Some(raw), 0));
    }
    out
}

#[test]
fn filter_drops_a_single_spike() {
    let mut f = Filter::<8>::new();
    for raw in [100, 100, 9000, 100, 100] {
        let v = f.despike(raw);
        f.push(v, 5000.0);
    }
    assert_eq!(f.mean(), 100.0);
    assert_eq!(f.spread(), 0);
    assert_eq!(f.len(), 5);
}

#[test]
fn filter_restarts_on_a_jump() {
    let mut f = Filter::<8>::new();
    for _ in 0..8 {
        f.push(0, 500.0);
    }
    assert!(f.is_full());
    f.push(1000, 500.0);
    assert_eq!(f.len(), 1);
    assert_eq!(f.mean(), 1000.0);
}

#[test]
fn power_on_tare_skips_the_first_samples() {
    let mut s = Scale::<8>::new(CFG, 0.0);
    feed(&mut s, 1234, 10); // skipped
    assert_eq!(s.mode(), Mode::Tare);
    assert_eq!(s.progress().0, 0);
    feed(&mut s, 1234, 16);
    assert_eq!(s.mode(), Mode::Weigh);
    feed(&mut s, 1234, 8);
    assert_eq!(s.net_counts(), 0.0);
    assert!(s.is_stable());
    assert_eq!(s.net_g(), None);
}

#[test]
fn two_step_calibration_reports_the_factor() {
    let mut s = Scale::<8>::new(CFG, 0.0);
    feed(&mut s, 1000, 26);
    assert_eq!(s.mode(), Mode::Weigh);

    s.start_calibration();
    assert_eq!(s.mode(), Mode::CalEmpty);
    s.cal_next();
    assert_eq!(feed(&mut s, 1000, 16), None);
    assert_eq!(s.mode(), Mode::CalLoad);

    let loaded = 1000 + 77 * 100;
    feed(&mut s, loaded, 5); // placing the mass
    s.cal_next();
    assert_eq!(feed(&mut s, loaded, 16), Some(100.0));
    assert_eq!(s.factor(), 100.0);
    assert_eq!(s.mode(), Mode::Weigh);

    feed(&mut s, loaded, 8);
    let g = s.net_g().unwrap();
    assert!((g - 77.0).abs() < 0.01, "{g}");
}

#[test]
fn calibration_without_a_load_fails() {
    let mut s = Scale::<8>::new(CFG, 50.0);
    feed(&mut s, 1000, 26);
    s.start_calibration();
    s.cal_next();
    feed(&mut s, 1000, 16);
    s.cal_next();
    assert_eq!(feed(&mut s, 1000, 16), None);
    assert_eq!(s.message(), Some(Msg::CalFailed));
    assert_eq!(s.factor(), 50.0);
}

#[test]
fn tare_and_cancel() {
    let mut s = Scale::<8>::new(CFG, 100.0);
    feed(&mut s, 1000, 26);
    feed(&mut s, 3000, 8);
    assert!((s.net_g().unwrap() - 20.0).abs() < 0.01);
    s.tare();
    assert_eq!(s.mode(), Mode::Tare);
    feed(&mut s, 3000, 16);
    feed(&mut s, 3000, 8);
    assert_eq!(s.net_g(), Some(0.0));

    s.start_calibration();
    s.cancel(10);
    assert_eq!(s.message(), Some(Msg::Cancelled));
    s.tick(10 + 1499);
    assert_eq!(s.mode(), Mode::Message);
    s.tick(10 + 1500);
    assert_eq!(s.mode(), Mode::Weigh);
}

#[test]
fn target_and_lost_device() {
    let mut s = Scale::<8>::new(CFG, 100.0);
    feed(&mut s, 0, 26);
    s.toggle_target(0);
    assert_eq!(s.message(), Some(Msg::LoadFirst));
    s.tick(2000);
    feed(&mut s, 5000, 8); // 50 g
    s.toggle_target(2000);
    assert_eq!(s.message(), Some(Msg::TargetSet));
    assert!(s.target_reached());

    s.on_sample(None, 0);
    assert!(s.no_device());
    assert!(!s.is_weighing());
    s.on_sample(Some(5000), 0);
    assert!(!s.no_device());
}
