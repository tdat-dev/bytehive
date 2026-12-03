//! The Settings drop-down (selectmenu.ts, selectmenu.css): the floating list
//! Settings opens in place of a Windows popup.

use super::*;

/// Which list is open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    /// Settings -> New agents start as.
    DefaultCli,
}

pub(super) struct Popup {
    pub pick: Pick,
    pub at: Point<Pixels>,
}

struct Opt {
    label: String,
    on: bool,
    id: String,
}

impl Inbox {
    fn options(&self, pick: Pick) -> Vec<Opt> {
        match pick {
            Pick::DefaultCli => {
                let now = &self.prefs.default_cli;
                std::iter::once(Opt { label: "Last used".to_string(), on: now == "last", id: "last".to_string() })
                    .chain(PRESETS.iter().map(|p| Opt { label: p.label.to_string(), on: now == p.id, id: p.id.to_string() }))
                    .collect()
            }
        }
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.popup = None;
        self.prefs.default_cli = id;
        self.prefs.save();
        cx.notify();
    }

    pub(super) fn popup_view(&self, popup: &Popup, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines = self.options(popup.pick).into_iter().enumerate().map(|(i, o)| {
            let Opt { label, on, id } = o;
            div()
                .id(("sm-opt", i))
                .flex()
                .items_center()
                .gap(px(8.0))
                .min_h(px(34.0))
                .pl(px(8.0))
                .pr(px(12.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .text_color(color(INK))
                .child(div().flex_none().size(px(16.0)).flex().items_center().justify_center().when(on, |t| t.child(icon("check", 14.0, color(INK)))))
                .child(div().flex_1().min_w_0().truncate().when(on, |l| l.font_weight(FontWeight::SEMIBOLD)).child(label))
                .hover(|l| l.bg(white(0.08)))
                .on_click(cx.listener(move |this, _, _, cx| this.choose(id.clone(), cx)))
        });
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.popup = None;
            cx.notify();
        });
        div().absolute().inset_0().on_mouse_down(MouseButton::Left, close).child(
            deferred(
                anchored().position(popup.at).snap_to_window().child(
                    div()
                        .id("sm-pop")
                        .min_w(px(220.0))
                        .max_w(px(360.0))
                        .p(px(5.0))
                        .rounded(px(14.0))
                        .bg(color(0x16171b))
                        .shadow(vec![
                            BoxShadow { color: hsla(0.0, 0.0, 0.0, 0.6), offset: point(px(0.0), px(22.0)), blur_radius: px(50.0), spread_radius: px(0.0), inset: false },
                            BoxShadow { color: hsla(0.0, 0.0, 0.0, 0.4), offset: point(px(0.0), px(2.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false },
                            ring(white(0.1)),
                        ])
                        .text_size(px(13.5))
                        .line_height(relative(1.3))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(lines),
                ),
            )
            .with_priority(1),
        )
    }

    /// selectmenu.ts: a list opens under its button, 6px below, left edges
    /// lined up; the same button again closes it.
    pub(super) fn open_popup(&mut self, pick: Pick, under: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.popup = if self.popup.as_ref().is_some_and(|p| p.pick == pick) { None } else { Some(Popup { pick, at: point(under.left(), under.bottom() + px(6.0)) }) };
        cx.notify();
    }
}

/// Where a list button was last drawn, so its list opens under it.
pub(super) type Spot = std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>;

/// An invisible layer over a button that keeps its Spot current.
pub(super) fn track(spot: &Spot) -> impl IntoElement + use<> {
    let spot = spot.clone();
    canvas(move |bounds, _, _| spot.set(bounds), |_, _, _, _| {}).absolute().size_full()
}

/// The last path segment, for a project's name (folderName).
pub(super) fn folder_name(dir: &str) -> String {
    let trimmed = dir.trim_end_matches(['\\', '/']);
    trimmed.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()).unwrap_or(dir).to_string()
}
