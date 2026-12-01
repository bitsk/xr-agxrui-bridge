use scene_contract::*;
use std::time::Duration;

#[test]
fn hit_and_sample_use_the_same_bounded_surface() {
    for radius in [None, Some(1.72)] {
        let s = SpatialSurfaceDesc::new(1.2, 0.7, radius).unwrap();
        for [u, v] in [[0.01, 0.01], [0.5, 0.5], [0.987, 0.132]] {
            let origin = [0.17, 0.19, 2.5];
            let point = s.point([u, v]);
            let ray = std::array::from_fn(|i| point[i] - origin[i]);
            let h = s.intersect(origin, ray).unwrap();
            assert!((h.t - 1.0).abs() < 1e-10);
            assert!((h.uv[0] - u).abs() * 3840.0 < 0.5 && (h.uv[1] - v).abs() * 2160.0 < 0.5);
        }
        assert!(s.intersect([0.0, 2.0, 1.0], [0.0, 0.0, -1.0]).is_none());
        assert!(s.intersect([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]).is_none());
    }
}

#[test]
fn wide_and_narrow_layouts_preserve_visible_extents_and_gaps() {
    let Layout::Arc(slots) = cockpit(FieldOfView::degrees(100.0).unwrap()).unwrap() else {
        panic!("expected arc")
    };
    assert!(slots[0].yaw_deg - slots[0].width_deg / 2.0 >= -50.0);
    for pair in slots.windows(2) {
        assert!(
            pair[1].yaw_deg - pair[0].yaw_deg - (pair[1].width_deg + pair[0].width_deg) / 2.0
                >= 3.0
        );
    }
    let Layout::FocusOnly { focus } = cockpit(FieldOfView::degrees(43.99).unwrap()).unwrap() else {
        panic!("expected a single focus slot")
    };
    assert_eq!(focus.yaw_deg, 0.0);
    assert!((0.75..=0.85).contains(&(focus.width_deg / 43.99)));
    let Layout::Orbit { focus, edge_hints } = cockpit(FieldOfView::degrees(44.0).unwrap()).unwrap()
    else {
        panic!("both hints fit at the boundary")
    };
    assert_eq!(focus.width_deg, 33.0);
    assert_eq!(
        edge_hints[1].yaw_deg - (edge_hints[1].width_deg + focus.width_deg) / 2.0,
        3.0
    );
    let Layout::Orbit { focus, edge_hints } = cockpit(FieldOfView::degrees(46.0).unwrap()).unwrap()
    else {
        panic!("expected orbit")
    };
    assert!((0.75..=0.85).contains(&(focus.width_deg / 46.0)));
    for hint in edge_hints {
        assert_eq!(hint.width_deg, 2.5);
        assert_eq!(hint.yaw_deg.abs() + hint.width_deg / 2.0, 23.0);
        assert!(hint.yaw_deg.abs() - (hint.width_deg + focus.width_deg) / 2.0 >= 3.0);
    }
}

#[test]
fn damped_motion_stays_in_front_and_undo_restores_the_entire_transaction() {
    let a = Pose::new(-35.0, 0.0, 0.6).unwrap();
    let b = Pose::new(35.0, 0.0, 0.6).unwrap();
    let mut previous = -35.0;
    for ms in 0..=320 {
        let [yaw, pitch, distance] = transition(a, b, Duration::from_millis(ms)).spherical();
        assert!(yaw >= previous && yaw <= 35.0 && distance >= 0.6);
        assert_eq!(pitch, 0.0);
        previous = yaw;
    }
    assert!(previous > 34.3);
    let start = || Scene {
        windows: vec![Window {
            id: "editor".into(),
            surface: SpatialSurfaceDesc::new(1.0, 0.5, None).unwrap(),
            pose: a,
        }],
        theme: "aether.qingkong".into(),
    };
    let mut stack = SpatialUndoStack::new(start());
    stack.apply(Scene {
        windows: Vec::new(),
        theme: "aether.xingye".into(),
    });
    stack.undo().unwrap();
    assert_eq!(stack.current(), &start());
    assert!(stack.undo().is_err());
    assert_eq!(stack.current(), &start());
}
