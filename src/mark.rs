use tiny_skia::*;

// A forward-leaning W with tapered entry and exit strokes.
// Extra weight at small sizes keeps both counters open in the tray.
#[allow(dead_code)] // Used by build.rs and the icon preview test.
pub fn mark(n: u32) -> Pixmap {
    let mut map = Pixmap::new(n, n).unwrap();
    let tr = Transform::from_scale(n as f32 / 100., n as f32 / 100.);
    let mut p = Paint::default();
    let mut b = PathBuilder::new();
    b.move_to(25., 1.);
    b.line_to(75., 1.);
    b.cubic_to(91., 1., 99., 9., 99., 25.);
    b.line_to(99., 75.);
    b.cubic_to(99., 91., 91., 99., 75., 99.);
    b.line_to(25., 99.);
    b.cubic_to(9., 99., 1., 91., 1., 75.);
    b.line_to(1., 25.);
    b.cubic_to(1., 9., 9., 1., 25., 1.);
    b.close();
    p.set_color_rgba8(35, 36, 40, 255);
    map.fill_path(&b.finish().unwrap(), &p, FillRule::Winding, tr, None);
    map.draw_pixmap(
        0,
        0,
        glyph(n).as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    map
}
pub fn glyph(n: u32) -> Pixmap {
    let mut map = Pixmap::new(n, n).unwrap();
    let tr = Transform::from_scale(n as f32 / 100., n as f32 / 100.);
    let mut p = Paint::default();
    let mut w = PathBuilder::new();
    let t = if n <= 20 { 2. } else { 0. };
    w.move_to(12., 30.);
    w.line_to(27. + t, 25.);
    w.line_to(30. + t, 60.);
    w.line_to(47., 28.);
    w.line_to(58. + t, 28.);
    w.line_to(61. + t, 60.);
    w.cubic_to(69., 47., 74., 34., 76., 24.);
    w.line_to(90., 20.);
    w.cubic_to(85., 39., 75., 58., 62., 75.);
    w.line_to(50. - t, 75.);
    w.line_to(47. - t, 46.);
    w.line_to(32., 75.);
    w.line_to(20. - t, 75.);
    w.close();
    p.set_color_rgba8(187, 244, 221, 255);
    map.fill_path(&w.finish().unwrap(), &p, FillRule::Winding, tr, None);
    map
}
