//! Private Wayland runner for scripts/benchmark.py. No production profile.
use gtk::{gio, glib, prelude::*};
use ritmiq_native::{
    assets::Fonts,
    shell::{
        Shell,
        model::{Panel, View},
    },
    theme,
};
use std::{io::Write, path::PathBuf};

fn painted(window: &gtk::Window) {
    let clock = window.frame_clock().unwrap();
    let wait = glib::MainLoop::new(None, false);
    let exit = wait.clone();
    let handler = clock.connect_after_paint(move |_| exit.quit());
    window.queue_draw();
    wait.run();
    clock.disconnect(handler);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(std::env::var("WLR_BACKENDS").as_deref(), Ok("headless"));
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    assert_eq!(home, glib::user_data_dir());
    assert!(home.join(".ritmiq-benchmark").is_file());
    let count: usize = std::env::var("RQ_COUNT")?.parse()?;
    gtk::init()?;
    let _fonts = Fonts::load()?;
    theme::install()?;
    let shell = Shell::local();
    shell.enable_mpris()?;
    shell.start_profile(vec![]);
    let win = gtk::Window::builder()
        .decorated(false)
        .default_width(1280)
        .default_height(720)
        .child(&shell.root)
        .build();
    if count > 0 {
        shell.navigate(View::Playlist(1));
    }
    win.present();
    painted(&win);
    let main = glib::MainContext::default();
    loop {
        let (_, pos, playing) = shell.position();
        println!("READY {} {} {pos} {playing}", win.width(), win.height());
        std::io::stdout().flush()?;
        let cmd = main
            .block_on(gio::spawn_blocking(|| {
                let mut input = String::new();
                std::io::stdin().read_line(&mut input).unwrap();
                input
            }))
            .unwrap();
        match cmd.trim() {
            "play" => shell.play((0..count).collect(), 0),
            "queue" => shell.toggle_panel(Panel::Queue),
            "add" => shell.navigate(View::AddSongs(8)),
            "list" => shell.navigate(View::Playlist(1)),
            "position" => {}
            "" | "quit" => break,
            _ => panic!("Acción de prueba desconocida"),
        }
        painted(&win);
    }
    shell.close_profile();
    win.destroy();
    Ok(())
}
