use super::*;
use rune::{Align, Color, Phase, ScrollSpec, Side, TextStyle, col, el, row, text, text_input};

type Rect = [f32; 4];
const INK: &str = "#182531";
const MUTED: &str = "#4B5F71";
const LINE: &str = "#D8E1E7";
const PAPER: &str = "#FFFFFF";
const BAR: &str = "#F1F4F6";
const ACCENT: &str = "#057569";
const RED: &str = "#B12B3C";

fn c(value: &str) -> Color {
    rune::color::hex(value).unwrap()
}
fn root((w, h): (f32, f32)) -> El {
    el().key("surface").size(w, h).fill(c("#FAFBFC"))
}
fn at([x, y, w, h]: Rect) -> El {
    col().absolute(x, y).size(w, h)
}
fn label(value: impl Into<String>, size: f32, bold: bool, color: &str) -> El {
    text(value)
        .font(TextStyle::new(size, if bold { 600. } else { 400. }))
        .color(c(color))
        .single_line()
}
fn caption(rect: Rect, value: &str, bold: bool) -> El {
    at(rect)
        .justify_center()
        .child(label(value, 14., bold, INK))
}
fn line(rect: Rect) -> El {
    at(rect).fill(c(LINE))
}
fn button(s: &Model, name: &'static str, title: &str, rect: Rect) -> El {
    let active = s.ctl.active();
    let enabled = match name {
        "start" => s.ready() || active,
        "range" => s.writable() && s.ctl.monitor.is_some(),
        "reset-range" => s.ctl.adjusting && !s.locked && !s.config_error,
        "refresh" | "reset" => s.writable(),
        _ => true,
    };
    let icon = match name {
        "debug" => "\u{e943}",
        "settings" => "\u{e713}",
        "range" => "\u{e7a8}",
        "refresh" => "\u{e72c}",
        "reset-range" | "reset" => "\u{e7a7}",
        "close" => "\u{e8bb}",
        "minimize" => "\u{e921}",
        "start" if active => "\u{e71a}",
        "start" => "\u{e768}",
        _ => "",
    };
    let key = match name {
        "close-range" => "close",
        "reset-range" => "reset",
        _ => name,
    };
    let top = rect[1] <= 5.;
    let primary = name == "start";
    let fg = if primary {
        PAPER
    } else if !enabled {
        "#8495A3"
    } else if name == "reset" {
        RED
    } else {
        INK
    };
    let bg = if !enabled && primary {
        "#7A909C"
    } else if primary {
        if active { RED } else { ACCENT }
    } else if top {
        BAR
    } else {
        PAPER
    };
    let mut b = row()
        .key(key)
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .center()
        .gap(6.)
        .no_window_drag()
        .role("button")
        .label(title)
        .fill(c(bg))
        .radius(if top { 0. } else { 6. });
    if !top && !primary {
        b = b.border(1., c("#BCCED9"));
    }
    if !icon.is_empty() {
        b = b.child(label(icon, 14., false, fg).span_family(0..icon.len(), "Segoe MDL2 Assets"));
    }
    if !matches!(name, "close" | "minimize") {
        b = b.child(label(title, 14., false, fg));
    }
    if enabled {
        let hover = if primary {
            if active { "#982132" } else { "#036458" }
        } else if name == "close" {
            "#FFCFD4"
        } else {
            "#E3EBF0"
        };
        b.hover(c(hover))
            .focusable(true)
            .on_press_tx(move |s: &mut Model, tx| s.action(name, tx))
    } else {
        b.disabled(true).inert()
    }
}

fn edit(s: &Model, name: &'static str, i: usize, rect: Rect) -> El {
    let draft = &s.drafts[i];
    let field = text_input(draft, TextStyle::new(14., 400.))
        .key(name)
        .label(name)
        .single_line()
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .px(6.)
        .py(3.)
        .color(c(INK))
        .caret_color(c(INK))
        .radius(3.)
        .border(1., c(if draft.focused { ACCENT } else { "#9EADB8" }));
    if !s.writable() {
        return field.fill(c(BAR)).disabled(true).inert();
    }
    field
        .fill(c(PAPER))
        .on_edit(move |s: &mut Model| &mut s.drafts[i])
        .on_input_change(move |s: &mut Model, _| s.edited(i))
        .on_submit(move |s: &mut Model, _| s.finish_edit(i))
        .on_focus_change(move |s: &mut Model, focused, _| {
            if !focused {
                s.finish_edit(i)
            }
        })
}
fn selected(s: &Model, name: &str) -> usize {
    match name {
        "key" => item_keys()
            .position(|k| k == s.options.key)
            .unwrap_or_default(),
        "hotkey" => (s.options.stop - 5) as usize,
        _ => s.selected.map_or(0, |i| i + 1),
    }
}
fn option(s: &Model, name: &str, index: usize) -> String {
    match name {
        "key" => key_label(item_keys().nth(index).unwrap()),
        "hotkey" => format!("Ctrl + Alt + F{}", index + 5),
        _ if index == 0 => "ウィンドウを選択".into(),
        _ => {
            let t = &s.targets[index - 1];
            format!("{}   (PID {})", t.title, t.pid)
        }
    }
}
fn picker(s: &Model, name: &'static str, menu: &'static str, rect: Rect) -> El {
    let value = if name == "target"
        && s.selected.is_none()
        && let Some(t) = &s.options.target_window
    {
        format!("{}（未接続）", t.title)
    } else {
        option(s, name, selected(s, name))
    };
    let field = row()
        .key(name)
        .role("combobox")
        .label(&value)
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .items_center()
        .px(7.)
        .gap(5.)
        .border(1., c("#9EADB8"))
        .radius(3.)
        .child(
            label(value, 14., false, INK)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .child(label("▾", 15., false, MUTED));
    if !s.writable() {
        return field.fill(c(BAR)).disabled(true).inert();
    }
    field
        .fill(c(PAPER))
        .hover(c("#EFF5F7"))
        .focusable(true)
        .on_press_tx(move |s: &mut Model, tx| {
            if s.flush(true) {
                s.menu = Some(menu);
                tx.scroll_to_instant("options", 0., 0.);
            }
        })
}
fn menu(s: &Model, root: El, main: bool) -> El {
    let Some(id) = s.menu else {
        return root;
    };
    if main != id.starts_with("main-") || !s.writable() {
        return root;
    }
    let (_, name) = id.split_once('-').unwrap();
    let count = match name {
        "key" => item_keys().count(),
        "hotkey" => 7,
        _ => s.targets.len() + 1,
    };
    let width = if main && name == "key" {
        198.
    } else if main {
        304.
    } else {
        288.
    };
    let current = selected(s, name);
    let rows = (0..count).map(|i| {
        let value = option(s, name, i);
        let on = current == i;
        col()
            .key(format!("{name}-{i}"))
            .role("option")
            .label(&value)
            .focusable(true)
            .checked(on)
            .focus_selected(on)
            .w_full()
            .h(27.)
            .min_h(27.)
            .px(7.)
            .justify_center()
            .fill(c(if on { "#D7F1ED" } else { PAPER }))
            .hover(c("#DFECF2"))
            .child(label(value, 14., on, INK).truncate())
            .on_press(move |s: &mut Model| s.choose(name, i))
    });
    root.child(
        col()
            .key(id)
            .role("listbox")
            .w(width)
            .h((count as f32 * 27.).min(if main { 108. } else { 189. }) + 4.)
            .anchored_fit(name, Side::Bottom, Align::Start, 2.)
            .modal(true, |s: &mut Model| s.menu = None)
            .fill(c(PAPER))
            .border(1., c("#8EA4B5"))
            .radius(4.)
            .px(2.)
            .py(2.)
            .child(
                col()
                    .key("options")
                    .w_full()
                    .grow(1.)
                    .shrink()
                    .min_h(0.)
                    .focus_group()
                    .scroll(ScrollSpec::default())
                    .children(rows),
            ),
    )
}

pub(super) fn main_view(s: &Model, _: &mut Cx<Model>) -> El {
    let active = s.ctl.active();
    let main = root(MAIN).children([
        at([0., 0., 448., 46.]).fill(c(BAR)).window_drag(),
        line([113., 15., 1., 16.]),
        line([222., 15., 1., 16.]),
        line([0., 46., 448., 1.]),
        button(s, "debug", "デバッグ", [7., 5., 106., 35.]),
        button(s, "settings", "詳細設定", [114., 5., 108., 35.]),
        button(s, "range", "範囲選択", [223., 5., 108., 35.]),
        button(s, "minimize", "最小化", [362., 0., 42., 46.]),
        button(s, "close", "閉じる", [404., 0., 44., 46.]),
        caption([20., 59., 300., 24.], "対象ウィンドウ", true),
        picker(s, "target", "main-target", [20., 90., 304., 26.]),
        button(s, "refresh", "再検索", [334., 86., 94., 32.]),
        caption([20., 127., 200., 24.], "アイテムの使用", true),
        caption([230., 127., 190., 24.], "間隔（ms）", true),
        picker(s, "key", "main-key", [20., 158., 198., 26.]),
        edit(s, "interval", 0, [230., 158., 198., 26.]),
        at([0., 214., 448., 70.]).fill(c(BAR)),
        line([0., 214., 448., 1.]),
        at([23., 244., 10., 10.])
            .radius(5.)
            .fill(c(if active { ACCENT } else { "#82929E" })),
        caption(
            [43., 229., 150., 40.],
            if active { "起動中" } else { "停止中" },
            true,
        )
        .key("status"),
        button(
            s,
            "start",
            if active { "停止" } else { "開始" },
            [248., 229., 180., 40.],
        ),
    ]);
    if let Some(msg) = &s.error {
        main.child(
            at([0., 0., 448., 284.])
                .key("alert")
                .role("alertdialog")
                .fill(c(INK).alpha(0.32))
                .modal(false, |s: &mut Model| s.error = None)
                .center()
                .child(
                    col()
                        .w(402.)
                        .max_h(262.)
                        .px(16.)
                        .py(16.)
                        .gap(12.)
                        .fill(c(PAPER))
                        .radius(8.)
                        .child(
                            col()
                                .key("message")
                                .min_h(22.)
                                .shrink()
                                .scroll(ScrollSpec::default())
                                .child(
                                    text(msg)
                                        .font(TextStyle::new(14., 400.))
                                        .color(c(INK))
                                        .w_full(),
                                ),
                        )
                        .child(
                            el().key("ok")
                                .role("button")
                                .focusable(true)
                                .w_full()
                                .h(32.)
                                .fill(c(ACCENT))
                                .radius(4.)
                                .center()
                                .child(label("OK", 14., true, PAPER))
                                .on_press(|s: &mut Model| s.error = None),
                        ),
                ),
        )
    } else {
        menu(s, main, true)
    }
}
pub(super) fn settings_view(s: &Model, _: &mut Cx<Model>) -> El {
    let mut layout = root(SETTINGS);
    for (i, (title, name)) in [
        ("対象ウィンドウ", "target_window"),
        ("食いつきの字幕", "bite_text"),
        ("正規表現", "use_regex"),
        ("アイテムの使用", "use_key"),
        ("投げ直しまで（ms）", "recast_delay_ms"),
        ("間隔（ms）", "ocr_interval_ms"),
        ("緊急停止キー", "stop_hotkey"),
        ("字幕の範囲", "subtitle_region"),
        ("初投待ち（0で無期限）", "first_cast"),
        ("食いつき待ち", "bite"),
        ("回収字幕待ち", "reel"),
        ("投げ字幕待ち", "recast"),
        ("食いつき字幕の消失待ち", "bite_absence"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = if i < 8 {
            13. + 37. * i as f32
        } else {
            363. + 37. * (i - 8) as f32
        };
        layout = layout
            .child(caption([16., y, 163., 26.], title, false))
            .child(
                at([178., y, 136., 26.])
                    .justify_center()
                    .child(label(name, 13., false, MUTED)),
            );
        if i != 7 {
            layout = layout.child(line([16., y + 31., 588., 1.]));
        }
        let r = [315., y, 288., 26.];
        let field = match i {
            0 => picker(s, "target", "settings-target", r),
            1 => edit(s, name, 2, r),
            2 => {
                let on = s.options.use_regex;
                let check = row()
                    .key("regex")
                    .role("checkbox")
                    .label("正規表現")
                    .checked(on)
                    .absolute(315., y)
                    .size(116., 25.)
                    .items_center()
                    .gap(7.)
                    .child(
                        el().size(15., 15.)
                            .border(1., c("#8799AB"))
                            .radius(3.)
                            .center()
                            .fill(c(if on { ACCENT } else { PAPER }))
                            .child(label(if on { "✓" } else { "" }, 13., true, PAPER)),
                    )
                    .child(label("有効", 14., false, INK));
                if s.writable() {
                    check
                        .focusable(true)
                        .on_press_tx(|s: &mut Model, tx| s.action("regex", tx))
                } else {
                    check.disabled(true).inert()
                }
            }
            3 => picker(s, "key", "settings-key", r),
            4 => edit(s, "delay", 3, r),
            5 => edit(s, "interval", 1, r),
            6 => picker(s, "hotkey", "settings-hotkey", r),
            7 => {
                for (j, (coord, key)) in [
                    ("左", "left"),
                    ("上", "top"),
                    ("右", "right"),
                    ("下", "bottom"),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = 315. + 74. * j as f32;
                    layout = layout
                        .child(
                            at([x, 267., 66., 22.])
                                .center()
                                .child(label(coord, 13., false, MUTED)),
                        )
                        .child(edit(s, key, 4 + j, [x, 289., 66., 26.]));
                }
                continue;
            }
            _ => edit(s, name, i, r),
        };
        layout = layout.child(field);
    }
    menu(
        s,
        layout.children([
            at([0., 322., 620., 34.]).fill(c(BAR)),
            caption([16., 322., 160., 34.], "タイムアウト（ms）", true),
            at([178., 322., 135., 34.]).justify_center().child(label(
                "timeouts_ms",
                13.,
                false,
                MUTED,
            )),
            button(s, "reset", "設定を初期化", [451., 549., 152., 36.]),
        ]),
        false,
    )
}

fn preview(s: &Model, range: bool) -> El {
    let rect = if range {
        [16., 16., 684., 385.]
    } else {
        [16., 50., 574., 323.]
    };
    let bg = at(rect).key("preview").fill(c("#192F3C"));
    let Some((w, h)) = s.image_size else {
        let message = if s.ctl.monitor.is_some() {
            "映像を待っています…"
        } else {
            "対象ウィンドウを選択してください"
        };
        return bg.center().child(label(message, 14., false, PAPER));
    };
    let ratio = (rect[2] / w).min(rect[3] / h);
    let (w, h) = (w * ratio, h * ratio);
    let mut image = at([(rect[2] - w) / 2., (rect[3] - h) / 2., w, h])
        .key("image")
        .pixels(&s.pixels);
    if range {
        image = image.on_drag(|s: &mut Model, d, _| {
            let norm = |v: f32, length: f32| (v / length * 10000.).clamp(0., 10000.) as u32;
            let (x, y) = (norm(d.start_x, d.w), norm(d.start_y, d.h));
            let (u, v) = (norm(d.x, d.w), norm(d.y, d.h));
            let region = Region([x.min(u), y.min(v), x.max(u), y.max(v)]);
            if d.phase == Phase::Up {
                s.drag = None;
                if !d.cancelled() {
                    s.set_region(region);
                }
            } else {
                s.drag = Some(region);
            }
        });
    }
    {
        let [l, t, r, b] = s
            .drag
            .unwrap_or(s.options.region)
            .0
            .map(|n| n as f32 / 10000.);
        image = image.child(
            at([w * l, h * t, w * (r - l), h * (b - t)])
                .key("selection")
                .border(2., c("#61FFD5"))
                .inert(),
        );
    }
    bg.child(image)
}

pub(super) fn debug_view(s: &Model, _: &mut Cx<Model>) -> El {
    root(DEBUG).children([
        caption([16., 10., 140., 30.], "画面プレビュー", true),
        at([155., 10., 310., 30.]).justify_center().child(label(
            s.ctl.preview_status(),
            13.,
            false,
            MUTED,
        )),
        button(s, "range", "範囲選択", [472., 10., 118., 31.]),
        preview(s, false),
        caption([16., 381., 200., 26.], "認識履歴", true),
        col()
            .key("history")
            .absolute(16., 413.)
            .size(574., 127.)
            .fill(c(PAPER))
            .border(1., c("#9EADB8"))
            .px(5.)
            .py(5.)
            .scroll(ScrollSpec::default())
            .child(
                text(
                    s.ctl
                        .history
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
                .w_full()
                .font(TextStyle::new(14., 400.))
                .color(c(INK))
                .selectable(true),
            ),
    ])
}
pub(super) fn range_view(s: &Model, _: &mut Cx<Model>) -> El {
    root(RANGE).children([
        preview(s, true),
        at([16., 414., 410., 33.]).justify_center().child(label(
            "ドラッグして字幕を囲む",
            14.,
            false,
            MUTED,
        )),
        button(s, "reset-range", "範囲リセット", [452., 414., 142., 33.]),
        button(s, "close-range", "閉じる", [604., 414., 96., 33.]),
    ])
}
