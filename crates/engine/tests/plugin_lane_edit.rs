use openpt_engine::demo::demo_engine;
use openpt_model::{AutoParam, Insert};
use serde_json::json;

fn log_param() -> (&'static str, &'static openpt_dsp::ParamInfo) {
    let info = openpt_dsp::plugin_info("eq_7band").unwrap();
    let p = info.params.iter().find(|p| p.taper == openpt_dsp::Taper::Log && p.min > 0.0).unwrap();
    ("eq_7band", p)
}

#[test]
fn dragging_a_segment_moves_every_point_by_the_same_travel() {
    let (plugin, p) = log_param();
    let mut e = demo_engine();
    let t = e.session().track_by_name("Kick").unwrap().id;
    e.session_mut().track_mut(t).unwrap().mixer.inserts[0] = Some(Insert::new(plugin));
    let param = AutoParam::Plugin { slot: 0, param: p.id.into() };
    let (a, b) = (p.from_normalized(0.2), p.from_normalized(0.6));
    let lane = e.session_mut().track_mut(t).unwrap().lane_mut(&param);
    lane.set_point(0, a);
    lane.set_point(1000, b);
    lane.set_point(5000, b);
    e.execute(
        "automation.trim_range",
        &json!({"track": t.0, "param": format!("plugin:a:{}", p.id), "start": 0, "end": 1000, "delta": 0.1, "points_only": true, "normalized": true}),
    )
    .unwrap();
    let lane = e.session().track(t).unwrap().lane(&param).unwrap();
    assert!((p.to_normalized(lane.points[0].value) - 0.3).abs() < 1e-3);
    assert!((p.to_normalized(lane.points[1].value) - 0.7).abs() < 1e-3);
    assert_eq!(lane.points[2].value, b, "a point outside keeps its exact value");
}

#[test]
fn thinning_keeps_the_shape_of_a_zero_to_one_parameter() {
    let mut e = demo_engine();
    let t = e.session().track_by_name("Kick").unwrap().id;
    let info = openpt_dsp::plugin_info("eq_7band").unwrap();
    let p = info.params.iter().find(|p| !p.is_stepped()).unwrap();
    e.session_mut().track_mut(t).unwrap().mixer.inserts[0] = Some(Insert::new("eq_7band"));
    let param = AutoParam::Plugin { slot: 0, param: p.id.into() };
    let lane = e.session_mut().track_mut(t).unwrap().lane_mut(&param);
    for (at, n) in [(0, 0.50), (100, 0.52), (200, 0.50), (300, 0.50), (400, 0.50)] {
        lane.set_point(at, p.from_normalized(n));
    }
    e.execute("automation.thin", &json!({"tracks": [t.0]})).unwrap();
    let lane = e.session().track(t).unwrap().lane(&param).unwrap();
    assert!(lane.points.iter().any(|q| q.at == 100), "{:?}", lane.points);
    assert!(lane.points.iter().all(|q| q.at != 300), "{:?}", lane.points);
}
