//! Anything that fades out where its list is cut off, as the lyrics do.
use super::sung::Fade;
use crate::theme::{Theme, set, t};
use gpui::prelude::*;
use gpui::*;

/// Draws what `build` makes. Near an edge of the list it is made several times over, and each time only a thin slice of
/// it is drawn, fainter than the last: GPUI has no masks. So it is only for things to look at, not to click.
pub struct Fading {
    fade: Fade,
    build: Box<dyn Fn() -> AnyElement>,
    whole: AnyElement,
    /// The palette it was asked for with: by the time slices are made, another may be set.
    theme: Theme,
}
impl Fading {
    pub fn new<E: IntoElement>(fade: &Fade, build: impl Fn() -> E + 'static) -> Self {
        let whole = build().into_any_element();
        Fading { fade: fade.clone(), build: Box::new(move || build().into_any_element()), whole, theme: t() }
    }
}
impl Element for Fading {
    type RequestLayoutState = ();
    /// The slices, or nothing where the whole is drawn.
    type PrepaintState = Option<Vec<(Bounds<Pixels>, AnyElement)>>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.whole.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let view = window.content_mask().bounds;
        let Some(slices) = self.fade.cut(bounds.top(), bounds.bottom(), view, window.scale_factor()) else {
            self.whole.prepaint(window, cx);
            return None;
        };
        let old = t();
        set(self.theme);
        let made = slices.into_iter().filter(|(_, k)| *k > 0.004).map(|(slice, k)| {
            let mut part = div().flex().w(bounds.size.width).h(bounds.size.height).opacity(k).child((self.build)()).into_any_element();
            part.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            (slice, part)
        });
        let made = made.collect();
        set(old);
        Some(made)
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        slices: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(slices) = slices else { return self.whole.paint(window, cx) };
        for (bounds, part) in slices {
            window.with_content_mask(Some(ContentMask { bounds: *bounds }), |window| part.paint(window, cx));
        }
    }
}
