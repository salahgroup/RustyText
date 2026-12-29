//! Starts RustyText.

use rt_writer::{App, Setup};

#[cfg(not(target_arch = "wasm32"))]
const ID: &str = "rustytext";

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let started = web_time::Instant::now();
    let mut setup = Setup { welcome: true, ..Setup::default() };
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--measure" {
            (setup.measure, setup.welcome) = (Some(started), false);
        } else if argument == "--screenshots" {
            setup.screenshots = arguments.next().map(Into::into);
        } else {
            setup.open = Some(argument.into());
        }
    }
    // A screenshot run must neither see nor leave anything of the user's.
    let scripted = setup.screenshots.is_some() || setup.measure.is_some();
    if !scripted {
        setup.recovery = eframe::storage_dir(ID).map(|d| d.join("recovery"));
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id(ID)
            .with_title("RustyText")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([560.0, 420.0]),
        persist_window: !scripted,
        // Frame times are only meaningful when the screen does not pace them.
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: setup.measure.is_none(), ..Default::default() },
        ..Default::default()
    };
    eframe::run_native(ID, options, Box::new(|cc| Ok(Box::new(App::new(cc, setup)))))
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast as _;
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("rustytext"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok());
        let Some(canvas) = canvas else { return };
        let creator: eframe::AppCreator<'static> = Box::new(|cc| {
            let setup = Setup { welcome: true, ..Setup::default() };
            Ok(Box::new(App::new(cc, setup)))
        });
        if let Err(error) = eframe::WebRunner::new().start(canvas, eframe::WebOptions::default(), creator).await {
            web_sys::console::error_1(&error);
        }
    });
}
