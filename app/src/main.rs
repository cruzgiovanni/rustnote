mod app_menu;
mod command_menu;
mod context_menu;
mod dates;
mod editor;
mod element;
mod history;
mod hotkey;
mod keys;
mod motion;
mod native_window;
mod note_list;
mod preferences;
mod search_field;
mod settings_window;
mod spelling;
mod style;
mod workspace;
mod wrap;

use gpui::{
    App, AppContext, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, point, px,
    size,
};
use gpui_platform::application;
use rustnote_core::settings::Settings;
use rustnote_core::store::Store;
use std::error::Error;
use workspace::{Library, Workspace};

const WINDOW_WIDTH: f32 = 560.;
const WINDOW_HEIGHT: f32 = 680.;
const MIN_WINDOW_WIDTH: f32 = 400.;
const MIN_WINDOW_HEIGHT: f32 = 320.;
const TRAFFIC_LIGHTS_X: f32 = 12.;
const TRAFFIC_LIGHTS_Y: f32 = 10.;

fn main() -> Result<(), Box<dyn Error>> {
    let root = Store::default_root().ok_or("HOME is not set")?;
    let library = Library::open(Store::open(&root)?)?;
    let settings_path = Settings::path_in(&root);
    let (hotkey_sender, hotkey_presses) = async_channel::bounded(1);

    let app = application().with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| cx.activate(true));
    app.run(move |cx: &mut App| {
        app_menu::register_handlers(cx);
        preferences::init(settings_path, hotkey_sender, cx);
        cx.spawn(async move |cx| {
            while hotkey_presses.recv().await.is_ok() {
                cx.update(app_menu::toggle_app);
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: Some(point(px(TRAFFIC_LIGHTS_X), px(TRAFFIC_LIGHTS_Y))),
            }),
            window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
            app_owns_titlebar_drag: true,
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            native_window::hide_traffic_lights(window);
            native_window::keep_content_still_while_resizing(window);
            window.on_window_should_close(cx, |_, cx| {
                cx.hide();
                false
            });
            cx.new(|cx| Workspace::new(library, window, cx))
        });
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| match opened {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    eprintln!("rustnote: could not open the window: {error:#}");
                    cx.quit();
                }
            });
        })
        .detach();
    });
    Ok(())
}
