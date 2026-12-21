use gpui::{Hsla, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{Message, msg_send};
use objc2_app_kit::{NSColor, NSView, NSWindow, NSWindowButton};
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

const TOP_LEFT_GRAVITY: &str = "topLeft";

pub fn hide_traffic_lights(window: &Window) {
    let native = ns_window(window);
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = native.standardWindowButton(kind) {
            button.setHidden(true);
        }
    }
}

pub fn keep_content_still_while_resizing(window: &Window) {
    let layer: Option<Retained<AnyObject>> = unsafe { msg_send![content_view(window), layer] };
    let layer = layer.expect("GPUI draws into a layer-backed view");
    let gravity = NSString::from_str(TOP_LEFT_GRAVITY);
    let _: () = unsafe { msg_send![&*layer, setContentsGravity: &*gravity] };
}

pub fn paint_background(window: &Window, color: Hsla) {
    let layer: Option<Retained<AnyObject>> = unsafe { msg_send![content_view(window), layer] };
    let layer = layer.expect("GPUI draws into a layer-backed view");
    let rgba = color.to_rgb();
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(
        rgba.r.into(),
        rgba.g.into(),
        rgba.b.into(),
        rgba.a.into(),
    )
    .CGColor();
    let _: () = unsafe { msg_send![&*layer, setBackgroundColor: &*color] };
}

pub fn show_shadow(window: &Window, shown: bool) {
    ns_window(window).setHasShadow(shown);
}

pub fn retained_content_view(window: &Window) -> Retained<NSView> {
    content_view(window).retain()
}

fn ns_window(window: &Window) -> Retained<NSWindow> {
    content_view(window)
        .window()
        .expect("the content view belongs to a window")
}

fn content_view(window: &Window) -> &NSView {
    let handle =
        HasWindowHandle::window_handle(window).expect("an open GPUI window has a native handle");
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        unreachable!("rustnote only runs on macOS");
    };
    unsafe { appkit.ns_view.cast().as_ref() }
}
