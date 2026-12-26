//! The signed-out welcome flow. With the made-up library it is acted out and contacts no one.
use crate::app::*;
use crate::motion::*;
use crate::release;
use crate::theme::t;
use crate::ui::*;
use crate::views::{DISCLAIMER, city_wash, logo, muimi_mark};
use gpui::prelude::*;
use gpui::*;
use std::time::Duration;

impl Sakura {
    /// Moves on after a pause, if the flow is still at `from`.
    pub fn gate_later(from: Gate, to: Option<Gate>, ms: u64, cx: &mut Cx) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            this.update(cx, |this, cx| {
                if this.gate == Some(from) {
                    this.gate = to;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn gate_view(&self, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let step = self.gate.unwrap_or(Gate::Done);
        let at = match step {
            Gate::Disclaimer | Gate::SignIn | Gate::Waiting => 0,
            Gate::Account => 1,
            Gate::Done => 2,
        };
        let dots = row().mt(u(8.)).gap(u(6.)).children((0..3).map(|i| {
            let (w, c) = if i == at {
                (24., th.accent())
            } else if i < at {
                (6., th.accent.a(0.6))
            } else {
                (6., th.white(0.15))
            };
            div().h(u(6.)).w(u(w)).rounded_full().bg(c)
        }));
        let title = |text: &'static str| div().mt(u(16.)).text_size(u(18.)).line_height(u(28.)).font_weight(FontWeight::BOLD).text_color(th.white(1.)).child(text);
        let text = |text: &'static str| div().mt(u(8.)).text_size(u(13.)).line_height(relative(1.625)).text_color(th.z(400)).child(text);
        let big = |id: &'static str, label: &'static str, tone: Tone| pill_button(id, label, None, tone).h(u(40.)).px(u(20.));
        let next = |id: &'static str, label: &'static str| big(id, label, Tone::Accent).child(ph("arrow-right", 16.));
        let accepted = self.gate_accepted;
        // The window is gone, but the gate still waits: the session has arrived.
        let reading = self.live.as_ref().is_some_and(|l| l.sign_in.is_none());
        let body = match step {
            Gate::Disclaimer => col()
                .child(title("Disclaimer"))
                .child(text(DISCLAIMER))
                .child(
                    row()
                        .id("gate-accept")
                        .mt(u(16.))
                        .gap(u(8.))
                        .text_size(u(13.))
                        .text_color(th.z(200))
                        .cursor_pointer()
                        .child(centre().size(u(16.)).rounded(u(3.)).border_1().map(|d| {
                            if accepted {
                                d.bg(th.accent()).border_color(th.accent()).text_color(crate::theme::WHITE.solid()).child(ph("check", 12.))
                            } else {
                                d.border_color(th.white(0.35))
                            }
                        }))
                        .child("I have read and accept this")
                        .on_click(act(cx, |s, _, _| s.gate_accepted ^= true)),
                )
                .child(row().mt(u(24.)).justify_end().child(next("gate-next", "Next").when(!accepted, |d| d.opacity(0.45).cursor_default()).on_click(act(cx, |s, _, _| {
                    if s.gate_accepted {
                        s.gate = Some(Gate::SignIn);
                    }
                })))),
            Gate::SignIn => col()
                .child(title("Sign in with YouTube"))
                .child(text("Cherry will open YouTube Music’s sign-in in a separate window, sign in there and we’ll continue here."))
                .child(
                    row()
                        .mt(u(24.))
                        .justify_between()
                        .child(pill_button("gate-back", "Back", Some("arrow-left"), Tone::Plain).h(u(40.)).px(u(16.)).on_click(act(cx, |s, _, _| s.gate = Some(Gate::Disclaimer))))
                        .child(next("gate-sign-in", "Sign in").on_click(act(cx, |s, _, cx| {
                            if s.live.is_some() {
                                return s.start_sign_in(cx);
                            }
                            s.gate = Some(Gate::Waiting);
                            Self::gate_later(Gate::Waiting, Some(Gate::Account), 2600, cx);
                        }))),
                )
                .when(self.electron.is_some(), |d| {
                    let label = if self.bringing { "Importing…" } else { "Import" };
                    d.child(
                        row()
                            .mt(u(24.))
                            .pt(u(16.))
                            .gap(u(16.))
                            .justify_between()
                            .border_t_1()
                            .border_color(th.white(0.06))
                            .child(div().min_w_0().text_size(u(12.)).line_height(relative(1.5)).text_color(th.z(400)).child("Import data from Cherry 2.x (Electron)"))
                            .child(pill_button("gate-import", label, Some("download-simple"), Tone::Plain).on_click(act(cx, |s, _, cx| s.bring_over(cx)))),
                    )
                }),
            Gate::Waiting => col()
                .child(title("Signing in"))
                .child(text(if reading { "You’re signed in. Finding your channels and playlists." } else { "Finish signing in, in the window that just opened." }))
                .child(col().mt(u(24.)).py(u(8.)).items_center().gap(u(16.)).child(spinner(64., t().white(1.))).child(
                    div().text_size(u(13.)).font_weight(FontWeight::MEDIUM).text_color(th.white(1.)).child(if reading {
                        "Loading your account…"
                    } else {
                        "Waiting for sign-in…"
                    }),
                ))
                .child(row().mt(u(24.)).justify_end().child(big("gate-cancel", "Cancel", Tone::Plain).on_click(act(cx, |s, _, _| s.cancel_sign_in())))),
            Gate::Account => {
                let rows = self.lib.channels.iter().enumerate().map(|(i, c)| {
                    let on = i == self.channel;
                    row()
                        .id(("gate-account", i))
                        .gap(u(12.))
                        .rounded(u(12.))
                        .px(u(12.))
                        .py(u(10.))
                        .cursor_pointer()
                        .map(|d| if on { d.bg(th.accent.a(0.15)) } else { d.glow(|s| s.bg(th.white(0.05))) })
                        .child(art(&c.art, 36., 18.))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().text_size(u(13.)).line_height(u(19.5)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(c.name.clone()))
                                .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).child(c.handle.clone())),
                        )
                        .when(on, |d| d.child(ph("check", 16.).text_color(th.accent2())))
                        .on_click(act(cx, move |s, _, _| s.channel = i))
                });
                col()
                    .child(title("Brand account"))
                    .child(text("Select the account that has all your music.").text_color(th.z(500)))
                    .child(col().mt(u(20.)).gap(u(4.)).children(rows))
                    .child(row().mt(u(24.)).justify_end().child(next("gate-account-next", "Next").on_click(act(cx, |s, _, cx| {
                        s.choose_channel(s.channel, cx);
                        s.gate = Some(Gate::Done);
                        Self::gate_later(Gate::Done, None, 1600, cx);
                    }))))
            }
            Gate::Done => col().child(title("Done.")).child(text("Welcome to Cherry :3")),
        };
        let card = glass(col(), 16.)
            .w(u(448.))
            .max_w_full()
            .p(u(32.))
            .shadow(drop_shadow(18., 50., 0.4))
            .child(div().flex().items_start().justify_between().child(logo(64.)).child(dots))
            .child({
                let k = once(("gate-step", step as usize), 320., cubic_out);
                body.relative().left(u(24. * (1. - k))).opacity(k)
            });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .px(u(24.))
            .py(u(64.))
            .child(div().absolute().top_0().left_0().right_0().h(u(480f32.min(l.h * 0.7))).child(city_wash(th.accent, self.rem)))
            .child(fly_in(card, "gate-card", 14., 520))
            .child(div().absolute().bottom(u(20.)).left(u(24.)).text_size(u(11.)).text_color(th.z(500)).child(format!(
                "v{VERSION} {} · {}",
                release::codename(VERSION),
                release::BUILD_DATE
            )))
            .child(muimi_mark().absolute().bottom(u(20.)).right(u(24.)).opacity(0.8))
            .into_any_element()
    }
}
