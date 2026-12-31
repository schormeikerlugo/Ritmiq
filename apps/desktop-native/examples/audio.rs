//! Integration check for the private PipeWire server created by scripts/audio-test.py.
mod common;
use common::{settle, snapshot};
use gtk::{glib, prelude::*};
use ritmiq_native::{
    assets::Fonts,
    audio,
    shell::{Shell, model::View},
    theme,
};
use std::{
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};

fn until(s: &Shell, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    let context = glib::MainContext::default();
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "Tiempo agotado, estado {:?}",
            s.position()
        );
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn controls<W: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Vec<W> {
    let mut result = Vec::new();
    let mut child = root.first_child();
    while let Some(w) = child {
        if let Ok(v) = w.clone().downcast::<W>() {
            result.push(v);
        }
        result.extend(controls::<W>(&w));
        child = w.next_sibling();
    }
    result
}

fn main() -> Result<(), Box<dyn Error>> {
    assert_eq!(
        std::env::var("PIPEWIRE_REMOTE").as_deref(),
        Ok("ritmiq-test")
    );
    let mut args = std::env::args_os().skip(1);
    let output = PathBuf::from(args.next().unwrap());
    let invalid = PathBuf::from(args.next().unwrap());
    let inputs: Vec<_> = args.map(PathBuf::from).collect();
    assert!(inputs.len() >= 2);
    std::fs::create_dir_all(&output)?;
    gtk::init()?;
    let _fonts = Fonts::load()?;
    theme::install()?;
    audio::init()?;
    let s = Shell::local();
    theme::reduce_motion(&s.root, true);
    let win = gtk::Window::builder()
        .decorated(false)
        .child(&s.root)
        .default_width(1000)
        .default_height(740)
        .build();
    win.present();
    settle(&s.root);
    settle(&s.root);
    snapshot(&s.root, output.join("local.png"))?;
    s.open_files(inputs.clone());
    until(&s, || s.position().0 == Some(0) && s.position().1 >= 1);
    s.toggle_play();
    assert!(!s.position().2);
    let paused = s.position().1;
    settle(&s.root);
    assert_eq!(s.position().1, paused);
    snapshot(&s.root, output.join("files.png"))?;
    s.seek(2);
    settle(&s.root);
    assert_eq!(s.position().1, 2);
    s.navigate(View::Settings);
    let eq = controls::<gtk::Switch>(&s.main);
    assert!(eq[0].is_sensitive());
    eq[0].set_active(true);
    let preset = controls::<gtk::DropDown>(&s.main);
    preset[0].set_selected(3);
    let bands = controls::<gtk::Scale>(&s.main);
    assert_eq!(bands.len(), 6);
    assert_eq!(bands[0].value(), 4.);
    bands[0].set_value(-2.5);
    assert_eq!(preset[0].selected(), 7);
    controls::<gtk::SpinButton>(&s.main)[0].set_value(1.);
    settle(&s.root);
    snapshot(&s.root, output.join("equalizer.png"))?;
    s.mute();
    s.mute();
    s.set_volume(40);
    s.toggle_play();
    for (i, path) in inputs.iter().enumerate() {
        until(&s, || {
            s.position().0 == Some(i) && s.position().1 >= 1 && s.position().2
        });
        println!(
            "{}: posición real {} s",
            path.file_name().unwrap().to_string_lossy(),
            s.position().1
        );
        s.seek(3);
    }
    until(&s, || !s.position().2);
    assert_eq!(s.position().0, Some(inputs.len() - 1));
    assert!(s.position().1 >= 4);
    s.toggle_play();
    until(&s, || s.position().1 == 1 && s.position().2);
    s.open_files(vec![inputs[0].clone()]);
    until(&s, || s.position().0 == Some(0) && s.position().2);
    s.open_files(vec![invalid]);
    until(&s, || !s.position().2);
    let notices = controls::<gtk::Label>(&s.root);
    assert!(
        notices
            .iter()
            .any(|l| l.text().starts_with("No se pudo reproducir"))
    );
    s.open_files(vec![inputs[0].clone()]);
    until(&s, || s.position().1 == 1 && s.position().2);
    s.shutdown();
    win.destroy();
    println!("Pausa, salto, EQ, avance automático, reinicio y recuperación: OK");
    Ok(())
}
