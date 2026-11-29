#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openpt_dsp::{ParamInfo, Taper, Unit};
use openpt_mix::param_value_at;
use openpt_model::{AutoParam, AutomationLane};

fn info(min: f32, max: f32, unit: Unit, taper: Taper) -> ParamInfo {
    ParamInfo { id: "p", name: "P", min, max, default: min, unit, taper, choices: &[] }
}

fn lane(points: &[(i64, f32)]) -> AutomationLane {
    let mut l = AutomationLane::new(AutoParam::Plugin { slot: 0, param: "p".into() });
    for (at, v) in points {
        l.set_point(*at, *v);
    }
    l
}

#[test]
fn a_frequency_ramp_moves_by_octaves() {
    let f = info(20.0, 20_480.0, Unit::Hz, Taper::Log);
    let l = lane(&[(0, 20.0), (1000, 20_480.0)]);
    let mid = param_value_at(&l, Some(&f), 500, 0.0);
    assert!((mid - 640.0).abs() < 1.0, "{mid}");
    assert_eq!(param_value_at(&l, Some(&f), 5000, 0.0), 20_480.0);
    assert_eq!(param_value_at(&l, Some(&f), -5, 0.0), 20.0);
}

#[test]
fn a_skewed_parameter_follows_its_own_curve() {
    let curve: &'static [f32] = Box::leak((0..65).map(|i| 100.0 * (i as f32 / 64.0).powi(3)).collect::<Vec<_>>().into_boxed_slice());
    let p = info(0.0, 100.0, Unit::None, Taper::Curve(curve));
    for n in [0.0, 0.1, 0.33, 0.5, 0.9, 1.0] {
        assert!((p.to_normalized(p.from_normalized(n)) - n).abs() < 0.01, "{n}");
    }
    let l = lane(&[(0, 0.0), (1000, 100.0)]);
    let mid = param_value_at(&l, Some(&p), 500, 0.0);
    assert!((mid - 12.5).abs() < 0.1, "{mid}");
}

#[test]
fn switches_and_choices_jump_at_the_point() {
    let c = info(0.0, 8.0, Unit::Choice, Taper::Linear);
    let l = lane(&[(0, 0.0), (1000, 8.0)]);
    assert_eq!(param_value_at(&l, Some(&c), 999, 0.0), 0.0);
    assert_eq!(param_value_at(&l, Some(&c), 1000, 0.0), 8.0);
    let empty = lane(&[]);
    assert_eq!(param_value_at(&empty, Some(&c), 5, 3.0), 3.0);
}
