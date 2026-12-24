//! Brings the window to the front on Wayland, with the token a second start got from the desktop. GPUI only does so with
//! a token it asks for itself, and those are refused unless the window was just used.
use gpui::Window;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

struct Nothing;
delegate_noop!(Nothing: XdgActivationV1);
impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

/// Does nothing on X11, where any program may raise its window.
pub fn bring(window: &Window, token: String) {
    let (Ok(display), Ok(surface)) = (HasDisplayHandle::display_handle(window), HasWindowHandle::window_handle(window)) else { return };
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) = (display.as_raw(), surface.as_raw()) else { return };
    // SAFETY: GPUI's own connection, which outlives this call. It stays GPUI's: a foreign one isn't closed on drop.
    let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) });
    // SAFETY: the window's surface, alive while the window is borrowed.
    let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) }) else { return };
    let Ok(surface) = WlSurface::from_id(&connection, id) else { return };
    // A queue of its own, so that GPUI's events stay GPUI's.
    let Ok((globals, queue)) = registry_queue_init::<Nothing>(&connection) else { return };
    let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ()) else { return };
    activation.activate(token, &surface);
    activation.destroy();
    _ = connection.flush();
}
