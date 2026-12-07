use egui::{Color32, FullOutput, Pos2, RawInput, Rect, Shape, pos2, vec2};
use serde_json::json;
use soundcraft_model::{ChannelFormat, Clip, TrackId, TrackKind};
use soundcraft_ui_egui::theme::Tokens;
use soundcraft_ui_egui::{Services, SoundApp, edit_window};

fn frame(ctx: &egui::Context, app: &mut SoundApp) -> FullOutput {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))), ..Default::default() };
    let mut out = ctx.run_ui(raw, |ui| {
        app.logic(ui.ctx());
        app.ui(ui);
    });
    out.textures_delta.clear();
    out
}

fn over(top: Color32, bg: Color32) -> [i32; 3] {
    let keep = 255 - i32::from(top.a());
    [(top.r(), bg.r()), (top.g(), bg.g()), (top.b(), bg.b())].map(|(t, b)| i32::from(t) + i32::from(b) * keep / 255)
}

fn near(a: [i32; 3], b: Color32) -> bool {
    a.iter().zip([b.r(), b.g(), b.b()]).all(|(x, y)| (x - i32::from(y)).abs() <= 6)
}

/// Numeric Grid lines retain their stacking order over clips in both themes.
#[test]
fn grid_lines_are_drawn_over_clips_while_shown() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    for theme in ["dark", "light"] {
        for shown in [true, false] {
            app.run("ui.theme", json!({"mode": theme})).unwrap();
            app.run("view.grid_lines", json!({"value": shown})).unwrap();
            frame(&ctx, &mut app);
            let out = frame(&ctx, &mut app);
            let t = Tokens::current();
            let s = app.engine.session().clone();
            let kick = s.track_by_name("Kick").unwrap();
            let clip = kick.clips()[0].clone();
            let [x0, y0, x1, y1] = app.edit_layout.timeline;
            let tl = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
            let row = app.edit_layout.rows.iter().find(|(id, _)| *id == kick.id.0).unwrap().1;
            let lane = Rect::from_min_max(pos2(tl.min.x, row[1]), pos2(tl.max.x, row[1] + kick.height.points()));
            let (cx0, cx1) = (edit_window::x_of(&s, tl, clip.start), edit_window::x_of(&s, tl, clip.end()));
            let body = out
                .shapes
                .iter()
                .position(|c| matches!(&c.shape, Shape::Rect(r) if r.rect.min.x == cx0 && r.rect.max.x == cx1 && r.rect.min.y == lane.min.y + 1.0))
                .unwrap();
            let lines: Vec<(usize, Color32)> = out
                .shapes
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match &c.shape {
                    Shape::LineSegment { points: [a, b], stroke }
                        if a.x == b.x && a.x > cx0 + 1.0 && a.x < cx1 - 1.0 && a.y == lane.min.y && b.y == lane.max.y =>
                    {
                        Some((i, stroke.color))
                    }
                    _ => None,
                })
                .collect();
            assert!(lines.len() > 4, "{theme} {shown}: {} lines", lines.len());
            assert!(lines.iter().all(|(i, _)| (*i > body) == shown), "{theme} {shown}");
            for (_, col) in &lines {
                let look = over(*col, t.playlist_bg);
                assert!(near(look, t.grid_line) || near(look, t.bar_line), "{theme} {shown}: {look:?}");
            }
        }
    }
}

/// Clips/Markers grid lines reach the timeline at memory-location boundaries.
#[test]
fn clips_markers_grid_draws_a_line_at_a_memory_location() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    let kick = app.engine.session().track_by_name("Kick").unwrap();
    let clip = &kick.clips()[0];
    let marker = clip.start + clip.length / 3;
    app.run("markers.add", json!({"at": marker, "name": "Grid target"})).unwrap();
    app.run("view.grid", json!({"format": "clips_markers", "lines": true})).unwrap();

    frame(&ctx, &mut app);
    let out = frame(&ctx, &mut app);
    let session = app.engine.session();
    let kick = session.track_by_name("Kick").unwrap();
    let [x0, y0, x1, y1] = app.edit_layout.timeline;
    let timeline = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let row = app.edit_layout.rows.iter().find(|(id, _)| *id == kick.id.0).unwrap().1;
    let lane = Rect::from_min_max(pos2(timeline.min.x, row[1]), pos2(timeline.max.x, row[1] + kick.height.points()));
    let expected_x = edit_window::x_of(session, timeline, marker);

    assert!(out.shapes.iter().any(|shape| {
        matches!(
            &shape.shape,
            Shape::LineSegment { points: [a, b], .. }
                if a.x == expected_x && b.x == expected_x && a.y == lane.min.y && b.y == lane.max.y
        )
    }));
}

/// Whether a vertical grid line spans the main lane of a visible track at the requested sample.
fn line_on_track(out: &FullOutput, app: &SoundApp, track: TrackId, at: i64) -> bool {
    let s = app.engine.session();
    let [x0, y0, x1, y1] = app.edit_layout.timeline;
    let timeline = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let row = app.edit_layout.rows.iter().find(|(id, _)| *id == track.0).unwrap().1;
    let bottom = row[1] + s.track(track).unwrap().height.points();
    let x = edit_window::x_of(s, timeline, at);
    out.shapes.iter().any(|shape| {
        matches!(&shape.shape, Shape::LineSegment { points: [a, b], .. }
            if a.x == x && b.x == x && a.y == row[1] && b.y == bottom)
    })
}

/// A synthetic 48 kHz, 120 BPM session keeps visible guides as the ordinary grid becomes too dense.
#[test]
fn wide_zoom_keeps_bar_guides_without_changing_snap_or_rulers() {
    let mut engine = soundcraft_engine::Engine::default();
    let s = engine.session_mut();
    s.sample_rate = soundcraft_time::SampleRate::HZ_48000;
    s.tempo.set_tempo(0, 120.0).unwrap();
    let track = s.add_track(TrackKind::Audio, ChannelFormat::Mono, Some("Grid test"));
    let mut app = SoundApp::new(engine, None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    app.run("view.grid", json!({"format": "bars_beats", "value": "1/4", "follow_main": false, "lines": true})).unwrap();
    app.run("view.ruler", json!({"ruler": "bars_beats", "visible": true})).unwrap();

    for (zoom, visible, suppressed) in
        [(3_000.0, 24_000, None), (8_000.0, 96_000, Some(24_000)), (16_000.0, 192_000, Some(96_000)), (1_000_000.0, 6_144_000, Some(96_000))]
    {
        app.run("view.zoom_set", json!({"samples_per_px": zoom})).unwrap();
        app.run("view.scroll", json!({"to": 0})).unwrap();
        frame(&ctx, &mut app);
        let out = frame(&ctx, &mut app);
        assert!(line_on_track(&out, &app, track, visible), "missing guide at zoom {zoom}");
        if let Some(at) = suppressed {
            assert!(!line_on_track(&out, &app, track, at), "crowded guide at zoom {zoom}");
        }
        let s = app.engine.session();
        assert_eq!(s.snap_to_grid(23_000), 24_000);
        if zoom >= 16_000.0 {
            let row = app.edit_layout.rows.iter().find(|(id, _)| *id == track.0).unwrap().1;
            let bottom = row[1] + s.track(track).unwrap().height.points();
            let positions: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::LineSegment { points: [a, b], .. } if a.x == b.x && a.y == row[1] && b.y == bottom => Some(a.x),
                    _ => None,
                })
                .collect();
            assert!((2..=600).contains(&positions.len()), "zoom {zoom}: {} guides", positions.len());
            assert!(positions.windows(2).all(|pair| pair[1] - pair[0] > 6.0), "zoom {zoom}: crowded guides");
        }
    }

    app.run("view.zoom_set", json!({"samples_per_px": 16_000.0})).unwrap();
    app.run("view.scroll", json!({"to": 100_000})).unwrap();
    frame(&ctx, &mut app);
    let on = frame(&ctx, &mut app);
    assert!(line_on_track(&on, &app, track, 192_000));
    assert!(!line_on_track(&on, &app, track, 288_000));

    app.run("view.grid_lines", json!({"value": false})).unwrap();
    let off = frame(&ctx, &mut app);
    assert!(!line_on_track(&off, &app, track, 192_000));
    let [x0, _, _, _] = app.edit_layout.timeline;
    let track_top = app.edit_layout.rows.iter().find(|(id, _)| *id == track.0).unwrap().1[1];
    let ruler_ticks = |out: &FullOutput| {
        out.shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::LineSegment { points: [a, b], .. } if a.x == b.x && a.x >= x0 && a.y != b.y && a.y < track_top && b.y <= track_top => {
                    Some([*a, *b])
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let ticks = ruler_ticks(&on);
    assert!(!ticks.is_empty());
    assert_eq!(ticks, ruler_ticks(&off));

    app.run("markers.add", json!({"at": 250_000, "name": "Grid control"})).unwrap();
    app.run("view.grid", json!({"format": "clips_markers", "lines": true})).unwrap();
    let clips_markers = frame(&ctx, &mut app);
    assert!(line_on_track(&clips_markers, &app, track, 250_000));
    assert!(!line_on_track(&clips_markers, &app, track, 192_000));
}

/// Shared frame lines reflect visible children, edited boundaries, scrolling and zoom on every lane.
#[test]
fn clips_markers_lines_refresh_across_lanes_and_hidden_open_folders() {
    let mut engine = soundcraft_engine::Engine::default();
    let s = engine.session_mut();
    let folder = s.add_track(TrackKind::Folder, ChannelFormat::Stereo, None);
    let child = s.add_track(TrackKind::Midi, ChannelFormat::Mono, None);
    let other = s.add_track(TrackKind::Midi, ChannelFormat::Mono, None);
    s.track_mut(folder).unwrap().hidden = true;
    s.track_mut(child).unwrap().folder = Some(folder);
    let clip = Clip::midi(s.new_clip_id(), "Visible", 1_200, 5_000, Default::default());
    let clip_id = clip.id;
    s.track_mut(child).unwrap().playlist_mut().unwrap().clips.push(clip);
    s.add_marker("Boundary", soundcraft_model::MarkerKind::Marker, 9_000, 9_000);
    s.edit.grid_clips_markers = true;
    s.edit.grid_lines = true;
    let mut app = SoundApp::new(engine, None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);

    for (start, marker, scroll, zoom) in [(1_200, 9_000, 0, 20.0), (3_000, 11_000, 0, 20.0), (3_000, 11_000, 1_000, 40.0)] {
        let s = app.engine.session_mut();
        s.find_clip_mut(clip_id).unwrap().start = start;
        s.markers[0].start = marker;
        s.markers[0].end = marker;
        s.edit.zoom.scroll = scroll;
        s.edit.zoom.samples_per_px = zoom;
        frame(&ctx, &mut app);
        let out = frame(&ctx, &mut app);
        assert!(!app.edit_layout.rows.iter().any(|(id, _)| *id == folder.0));
        for track in [child, other] {
            assert!(line_on_track(&out, &app, track, start));
            assert!(line_on_track(&out, &app, track, marker));
            if start != 1_200 {
                assert!(!line_on_track(&out, &app, track, 1_200));
                assert!(!line_on_track(&out, &app, track, 9_000));
            }
        }
    }

    app.engine.session_mut().track_mut(folder).unwrap().folder_open = false;
    frame(&ctx, &mut app);
    let out = frame(&ctx, &mut app);
    assert!(!app.edit_layout.rows.iter().any(|(id, _)| *id == child.0));
    assert!(!line_on_track(&out, &app, other, 3_000));
    assert!(line_on_track(&out, &app, other, 11_000));
}
