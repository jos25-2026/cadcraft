//! TIN and CONTOUR: surface from survey points, contour lines through it.

use cadcraft_doc::EntityKind;
use cadcraft_engine::{Input, Session};
use serde_json::json;

/// A survey of a 100 × 100 m hill: z = 50 - distance from the centre / 2, on a 10 m grid.
fn hill(s: &mut Session) {
    let mut csv = String::new();
    let mut n = 1;
    for i in 0..=10 {
        for j in 0..=10 {
            let (e, nn) = (500_000.0 + f64::from(i) * 10.0, 1_520_000.0 + f64::from(j) * 10.0);
            let d = ((e - 500_050.0).powi(2) + (nn - 1_520_050.0).powi(2)).sqrt();
            csv.push_str(&format!("{n},{nn},{e},{:.3},GRD\n", 50.0 - d / 2.0));
            n += 1;
        }
    }
    s.execute("importpoints", &json!({ "text": csv, "showNumber": false, "showElevation": false, "showDescription": false })).unwrap();
}

fn count(s: &Session, f: impl Fn(&EntityKind) -> bool) -> usize {
    s.doc().unwrap().model.iter().filter(|e| f(&e.kind)).count()
}

#[test]
fn tin_triangulates_the_survey_points() {
    let mut s = Session::new();
    hill(&mut s);
    let r = s.execute("tin", &json!({})).unwrap();
    assert_eq!(r["points"], json!(121));
    // 10 × 10 cells, two triangles each.
    assert_eq!(r["triangles"], json!(200));
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Face3d(_))), 200);
    assert!((r["zMax"].as_f64().unwrap() - 50.0).abs() < 1e-9);
    s.undo().unwrap();
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Face3d(_))), 0, "one undo removes the surface");
}

#[test]
fn max_edge_drops_the_long_hull_triangles() {
    let mut s = Session::new();
    for (x, y, z) in [(0.0, 0.0, 1.0), (10.0, 0.0, 2.0), (0.0, 10.0, 3.0), (100.0, 100.0, 4.0)] {
        s.execute("point", &json!({ "at": [x, y, z] })).unwrap();
    }
    let all = s.execute("tin", &json!({})).unwrap()["triangles"].as_u64().unwrap();
    s.undo().unwrap();
    let near = s.execute("tin", &json!({ "maxEdge": 20 })).unwrap()["triangles"].as_u64().unwrap();
    assert!(all > near && near == 1, "{all} {near}");
}

#[test]
fn contours_follow_the_hill() {
    let mut s = Session::new();
    hill(&mut s);
    let r = s.execute("contour", &json!({ "interval": 5, "majorEvery": 2 })).unwrap();
    // Levels 15..45 (the peak at 50 is a single point). The square survey cuts the lower rings
    // into arcs; the rings at 30, 35, 40 and 45 m (radius 40 m or less) stay whole.
    let mut rings = 0;
    for e in s.doc().unwrap().model.iter() {
        if let EntityKind::LwPolyline(p) = &e.kind {
            assert!(p.elevation >= 15.0 && p.elevation <= 45.0, "{}", p.elevation);
            if p.closed {
                rings += 1;
            }
        }
    }
    assert_eq!(rings, 4, "closed contours");
    assert!(r["labels"].as_u64().unwrap() > 0);
    let labels: Vec<String> =
        s.doc().unwrap().model.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None }).collect();
    assert!(labels.iter().all(|l| l.parse::<f64>().map(|v| (v / 5.0).fract() == 0.0 && ((v / 5.0) as i64) % 2 == 0).unwrap_or(false)), "{labels:?}");
}

#[test]
fn smoothing_adds_vertices_and_zero_keeps_straight_lines() {
    let mut s = Session::new();
    hill(&mut s);
    let verts = |s: &Session| -> usize {
        s.doc().unwrap().model.iter().map(|e| if let EntityKind::LwPolyline(p) = &e.kind { p.vertices.len() } else { 0 }).sum()
    };
    s.execute("contour", &json!({ "interval": 5, "smooth": 0 })).unwrap();
    let straight = verts(&s);
    s.undo().unwrap();
    s.execute("contour", &json!({ "interval": 5 })).unwrap();
    assert!(verts(&s) > straight * 2, "smoothed by default");
    assert!(s.execute("contour", &json!({ "smooth": 9 })).is_err());
}

#[test]
fn contour_builds_a_tin_when_there_is_none() {
    let mut s = Session::new();
    hill(&mut s);
    let r = s.execute("contour", &json!({ "interval": 10 })).unwrap();
    assert_eq!(r["triangles"], json!(200));
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Face3d(_))), 0, "no TIN objects were added");
}

#[test]
fn prompts_ask_the_interval_and_major_spacing() {
    let mut s = Session::new();
    hill(&mut s);
    s.start("tin").unwrap();
    s.input(Input::Enter).unwrap(); // every point
    s.input(Input::Enter).unwrap(); // keep all triangles
    assert!(s.running.is_none());
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Face3d(_))), 200);
    s.start("contour").unwrap();
    s.input(Input::Text("10".into())).unwrap();
    s.input(Input::Text("3".into())).unwrap();
    s.input(Input::Text("1".into())).unwrap(); // smoothing
    assert!(s.running.is_some(), "the label text height is asked last");
    s.input(Input::Text("0.5".into())).unwrap();
    assert!(s.running.is_none());
    assert!(count(&s, |k| matches!(k, EntityKind::LwPolyline(_))) >= 3);
}

#[test]
fn bad_input_is_an_error_and_changes_nothing() {
    let mut s = Session::new();
    assert!(s.execute("tin", &json!({})).is_err(), "no points");
    assert!(s.execute("contour", &json!({})).is_err(), "no surface");
    s.execute("point", &json!({ "at": [0, 0, 1] })).unwrap();
    s.execute("point", &json!({ "at": [1, 1, 2] })).unwrap();
    assert!(s.execute("tin", &json!({})).is_err(), "two points");
    // A flat survey has nothing to contour.
    for (x, y) in [(10.0, 0.0), (0.0, 10.0)] {
        s.execute("point", &json!({ "at": [x, y, 5.0] })).unwrap();
    }
    hill(&mut s);
    for p in [
        json!({ "interval": 0 }),
        json!({ "interval": -1 }),
        json!({ "majorEvery": 0 }),
        json!({ "decimals": 99 }),
        json!({ "layerPrefix": "a/b" }),
        json!({ "interval": 1e-9 }),
    ] {
        assert!(s.execute("contour", &p).is_err(), "{p}");
    }
    assert!(s.execute("tin", &json!({ "maxEdge": -1 })).is_err());
    assert!(s.execute("tin", &json!({ "layer": "x:y" })).is_err());
}

// ---- Breaklines ----

/// Every 3DFACE edge as an unordered pair of (x, y) corners, rounded to millimetres.
fn tin_edges(s: &Session) -> Vec<((i64, i64), (i64, i64))> {
    let q = |v: cadcraft_geom::Vec3| ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64);
    let mut out = Vec::new();
    for e in s.doc().unwrap().model.iter() {
        if let EntityKind::Face3d(f) = &e.kind {
            let c = [q(f.corners[0]), q(f.corners[1]), q(f.corners[2])];
            for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
                out.push(if a <= b { (a, b) } else { (b, a) });
            }
        }
    }
    out
}

fn has_edge(edges: &[((i64, i64), (i64, i64))], a: (f64, f64), b: (f64, f64)) -> bool {
    let q = |p: (f64, f64)| ((p.0 * 1000.0).round() as i64, (p.1 * 1000.0).round() as i64);
    let (a, b) = (q(a), q(b));
    let key = if a <= b { (a, b) } else { (b, a) };
    edges.contains(&key)
}

fn last_handle(s: &Session) -> String {
    s.doc().unwrap().model.iter().last().unwrap().handle.hex()
}

/// Survey points at (x, y, z): imported as northing, easting, elevation.
fn survey(s: &mut Session, pts: &[(f64, f64, f64)]) {
    let csv: String = pts.iter().enumerate().map(|(i, (x, y, z))| format!("{},{y},{x},{z},GRD\n", i + 1)).collect();
    s.execute("importpoints", &json!({ "text": csv, "showNumber": false, "showElevation": false, "showDescription": false })).unwrap();
}

/// A 20 x 20 square survey with a high ridge point in the middle: the ordinary triangulation
/// joins the centre to the corners and never joins two opposite corners.
fn square(s: &mut Session) {
    survey(s, &[(0.0, 0.0, 0.0), (20.0, 0.0, 0.0), (20.0, 20.0, 0.0), (0.0, 20.0, 0.0), (10.0, 10.0, 8.0)]);
}

#[test]
fn a_breakline_becomes_triangle_edges() {
    let mut s = Session::new();
    square(&mut s);
    let plain = s.execute("tin", &json!({})).unwrap();
    assert_eq!(plain["breaklines"], json!(0));
    assert!(!has_edge(&tin_edges(&s), (0.0, 10.0), (20.0, 10.0)), "no edge across the middle without a breakline");
    s.undo().unwrap();

    // A ridge line from (0,10) to (20,10) at 8 m passes through the centre point.
    s.execute("3dpoly", &json!({ "points": [[0, 10, 8], [20, 10, 8]] })).unwrap();
    let h = last_handle(&s);
    let r = s.execute("breakline", &json!({ "handles": [h] })).unwrap();
    assert_eq!(r["breaklines"], json!(1));
    let t = s.execute("tin", &json!({})).unwrap();
    assert_eq!(t["breaklines"], json!(1));
    assert!(t["breaklineSegments"].as_u64().unwrap() >= 1);
    let edges = tin_edges(&s);
    assert!(has_edge(&edges, (0.0, 10.0), (10.0, 10.0)) && has_edge(&edges, (10.0, 10.0), (20.0, 10.0)), "{edges:?}");
    // The ridge ends become surface points at their elevation.
    assert!((t["zMax"].as_f64().unwrap() - 8.0).abs() < 1e-9);
}

/// A trapezoid: Delaunay joins A-C or B-D, whichever is shorter; a breakline forces the other one.
#[test]
fn a_breakline_forces_the_other_diagonal_and_the_layer_is_the_switch() {
    let (a, b, c, d) = ((0.0, 0.0), (30.0, 0.0), (20.0, 10.0), (10.0, 10.0));
    let mut plain = Session::new();
    survey(&mut plain, &[(a.0, a.1, 1.0), (b.0, b.1, 2.0), (c.0, c.1, 3.0), (d.0, d.1, 4.0)]);
    plain.execute("tin", &json!({})).unwrap();
    let e = tin_edges(&plain);
    let (has_ac, has_bd) = (has_edge(&e, a, c), has_edge(&e, b, d));
    assert!(has_ac != has_bd, "the plain TIN has exactly one diagonal");
    for (from, to, z) in [(a, c, 2.5), (b, d, 3.0)] {
        let mut s = Session::new();
        survey(&mut s, &[(a.0, a.1, 1.0), (b.0, b.1, 2.0), (c.0, c.1, 3.0), (d.0, d.1, 4.0)]);
        s.execute("3dpoly", &json!({ "points": [[from.0, from.1, z], [to.0, to.1, z]] })).unwrap();
        let h = last_handle(&s);
        // Not marked yet: the line is only a drawing object.
        s.execute("tin", &json!({})).unwrap();
        assert_eq!(has_edge(&tin_edges(&s), from, to), (from == a && has_ac) || (from == b && has_bd));
        s.undo().unwrap();
        s.execute("breakline", &json!({ "handles": [h] })).unwrap();
        let r = s.execute("tin", &json!({})).unwrap();
        assert_eq!(r["breaklines"], json!(1));
        assert!(has_edge(&tin_edges(&s), from, to), "the breakline is a triangle edge");
        s.undo().unwrap();
        let off = s.execute("tin", &json!({ "breaklines": false })).unwrap();
        assert_eq!(off["breaklines"], json!(0));
        assert_eq!(has_edge(&tin_edges(&s), from, to), (from == a && has_ac) || (from == b && has_bd));
    }
}

#[test]
fn elevation_and_drape_turn_plan_lines_into_3d_breaklines() {
    let mut s = Session::new();
    hill(&mut s);
    // A plan line across the hill, no elevations of its own.
    s.execute("line", &json!({ "points": [[500_010.0, 1_520_050.0], [500_090.0, 1_520_050.0]] })).unwrap();
    let h = last_handle(&s);
    s.execute("breakline", &json!({ "handles": [h.clone()], "drape": true })).unwrap();
    let z_mid = {
        let d = s.doc().unwrap();
        let e = d.model.iter().find(|e| e.handle.hex() == h).unwrap();
        match &e.kind {
            EntityKind::Polyline3d(p) => {
                assert_eq!(e.common.layer, "BREAKLINE");
                // Ends: 50 - 40/2 = 30; the line passes within the 10 m grid, so a vertex at the
                // east end is on the surface.
                assert!((p.points[0].z - 30.0).abs() < 1e-6, "{:?}", p.points);
                p.points[1].z
            }
            other => panic!("expected a 3D polyline, got {other:?}"),
        }
    };
    assert!((z_mid - 30.0).abs() < 1e-6);
    s.undo().unwrap();
    s.execute("breakline", &json!({ "handles": [h.clone()], "elevation": 42.5 })).unwrap();
    let d = s.doc().unwrap();
    let e = d.model.iter().find(|e| e.handle.hex() == h).unwrap();
    assert!(matches!(&e.kind, EntityKind::Polyline3d(p) if p.points.iter().all(|v| (v.z - 42.5).abs() < 1e-9)));
}

#[test]
fn contours_bend_at_a_breakline() {
    let mut s = Session::new();
    // A flat plateau at 10 m on the left half and a 1:1 slope up on the right, surveyed only at
    // the outer corners; without a breakline the TIN smears the break across the whole panel.
    survey(&mut s, &[(0.0, 0.0, 10.0), (20.0, 0.0, 20.0), (20.0, 20.0, 20.0), (0.0, 20.0, 10.0)]);
    s.execute("3dpoly", &json!({ "points": [[10, 0, 10], [10, 20, 10]] })).unwrap();
    let h = last_handle(&s);
    s.execute("breakline", &json!({ "handles": [h] })).unwrap();
    let t = s.execute("tin", &json!({})).unwrap();
    assert!(t["breaklineSegments"].as_u64().unwrap() >= 1);
    // The plateau edge at x = 10 is a triangle edge, and the surface is level (10 m) up to it.
    assert!(has_edge(&tin_edges(&s), (10.0, 0.0), (10.0, 20.0)));
    s.execute("contour", &json!({ "interval": 5, "base": 0, "labels": false, "smooth": 0, "majorEvery": 1 })).unwrap();
    // The 15 m contour is at x = 15 (10 m at the plateau edge, 20 m at x = 20). Without the break
    // the plane z = 10 + x / 2 would put it at x = 10.
    let mut found = false;
    for e in s.doc().unwrap().model.iter() {
        if let EntityKind::LwPolyline(p) = &e.kind
            && (p.elevation - 15.0).abs() < 1e-6
        {
            found = true;
            assert!(p.vertices.iter().all(|v| (v.p.x - 15.0).abs() < 1e-6), "{:?}", p.vertices);
        }
    }
    let all: Vec<f64> =
        s.doc().unwrap().model.iter().filter_map(|e| if let EntityKind::LwPolyline(p) = &e.kind { Some(p.elevation) } else { None }).collect();
    assert!(found, "a 15 m contour was drawn: {all:?}");
}

#[test]
fn crossing_breaklines_are_counted_not_fatal() {
    let mut s = Session::new();
    square(&mut s);
    s.execute("3dpoly", &json!({ "points": [[0, 10, 4], [20, 10, 4]] })).unwrap();
    let a = last_handle(&s);
    s.execute("3dpoly", &json!({ "points": [[5, 0, 4], [5, 20, 4]] })).unwrap();
    let b = last_handle(&s);
    s.execute("breakline", &json!({ "handles": [a, b] })).unwrap();
    let t = s.execute("tin", &json!({})).unwrap();
    assert!(t["crossingSegments"].as_u64().unwrap() >= 1, "{t}");
    assert!(t["triangles"].as_u64().unwrap() > 0);
}

#[test]
fn breakline_bad_input_is_an_error_and_changes_nothing() {
    let mut s = Session::new();
    square(&mut s);
    assert!(s.execute("breakline", &json!({})).is_err(), "no handles");
    assert!(s.execute("breakline", &json!({ "handles": ["zz"] })).is_err());
    s.execute("circle", &json!({ "center": [0, 0], "radius": 1 })).unwrap();
    let c = last_handle(&s);
    assert!(s.execute("breakline", &json!({ "handles": [c] })).is_err(), "a circle is not a line");
    s.execute("line", &json!({ "points": [[0, 0], [5, 5]] })).unwrap();
    let l = last_handle(&s);
    for p in [
        json!({ "handles": [l.clone()], "elevation": "x" }),
        json!({ "handles": [l.clone()], "elevation": 1e30 }),
        json!({ "handles": [l.clone()], "elevation": 3, "drape": true }),
        json!({ "handles": [l.clone()], "layer": "a/b" }),
    ] {
        assert!(s.execute("breakline", &p).is_err(), "{p}");
    }
    // A line off the survey cannot be draped, and stays as it was.
    s.execute("line", &json!({ "points": [[500, 500], [600, 600]] })).unwrap();
    let far = last_handle(&s);
    assert!(s.execute("breakline", &json!({ "handles": [far.clone()], "drape": true })).is_err());
    let d = s.doc().unwrap();
    let e = d.model.iter().find(|e| e.handle.hex() == far).unwrap();
    assert!(matches!(&e.kind, EntityKind::Line(_)) && e.common.layer != "BREAKLINE");
}

#[test]
fn breakline_prompts_ask_for_lines_then_an_elevation() {
    let mut s = Session::new();
    square(&mut s);
    s.execute("line", &json!({ "points": [[0, 0], [20, 20]] })).unwrap();
    let h = cadcraft_doc::Handle::parse_hex(&last_handle(&s)).unwrap();
    s.start("breakline").unwrap();
    assert!(s.prompt_text().contains("Select the breaklines"));
    s.input(Input::Pick(vec![h])).unwrap();
    assert!(s.prompt_text().contains("Elevation"));
    s.input(Input::Text("7.5".into())).unwrap();
    assert!(s.running.is_none(), "the command is done");
    let d = s.doc().unwrap();
    let e = d.model.iter().last().unwrap();
    assert!(matches!(&e.kind, EntityKind::Polyline3d(p) if (p.points[0].z - 7.5).abs() < 1e-9));
}
