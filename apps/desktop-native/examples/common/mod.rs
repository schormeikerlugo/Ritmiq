use gtk::{glib, graphene, gsk, prelude::*};
use std::{error::Error, path::PathBuf};

pub fn snapshot(widget: &impl IsA<gtk::Widget>, path: PathBuf) -> Result<(), Box<dyn Error>> {
    let (width, height) = (widget.width(), widget.height());
    let snapshot = gtk::Snapshot::new();
    widget
        .parent()
        .ok_or("Sin ventana")?
        .snapshot_child(widget, &snapshot);
    let node = snapshot
        .to_node()
        .ok_or_else(|| format!("Captura vacía: {path:?}"))?;
    let renderer = gsk::CairoRenderer::new();
    renderer.realize_for_display(&widget.display())?;
    let viewport = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture = renderer.render_texture(node, Some(&viewport));
    renderer.unrealize();
    texture.save_to_png(path)?;
    Ok(())
}

// Broadway throttles unmanned displays to ~1 FPS. Wait for a real allocation
// and paint, rather than assuming a given elapsed time implies a new frame.
pub fn settle(widget: &impl IsA<gtk::Widget>) {
    let clock = widget.frame_clock().expect("Reloj GTK");
    let loop_ = glib::MainLoop::new(None, false);
    let exit = loop_.clone();
    let id = clock.connect_after_paint(move |_| exit.quit());
    widget.queue_draw();
    loop_.run();
    clock.disconnect(id);
}
