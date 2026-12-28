use super::*;

const BG: u32 = rgb(250, 251, 252);
const BAR: u32 = rgb(241, 244, 246);
const INK: u32 = rgb(24, 37, 49);
const MUTED: u32 = rgb(75, 95, 113);
const LINE: u32 = rgb(216, 225, 231);
const WHITE: u32 = rgb(255, 255, 255);
const ACCENT: u32 = rgb(5, 117, 105);
const RED: u32 = rgb(177, 43, 60);

fn label(dc: HDC, mut r: RECT, font: HFONT, color: u32, t: &str, align: u32) {
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            wide(t).as_ptr(),
            -1,
            &mut r,
            DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | align,
        );
        SelectObject(dc, old);
    }
}
fn rounded(dc: HDC, r: RECT, color: u32, edge: u32, d: i32) {
    unsafe {
        let b = CreateSolidBrush(color);
        let p = CreatePen(PS_SOLID, 1, edge);
        let ob = SelectObject(dc, b);
        let op = SelectObject(dc, p);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(b);
        DeleteObject(p);
    }
}
pub(super) fn button(info: &DRAWITEMSTRUCT) {
    let id = info.CtlID;
    let h = info.hwndItem;
    let title = text(h);
    let dc = info.hDC;
    let dpi = unsafe { GetDpiForWindow(h) };
    let s = |v| scale(v, dpi);
    let mut bounds = info.rcItem;
    let disabled = info.itemState & ODS_DISABLED != 0;
    let down = info.itemState & ODS_SELECTED != 0;
    let top = matches!(id, DEBUG | DETAILS | EXIT | MINIMIZE)
        || id == ADJUST && unsafe { GetWindow(GetParent(h), GW_OWNER).is_null() };
    let bg = if top || id == START { BAR } else { BG };
    fill(dc, bounds, bg);
    let mut color = if disabled {
        rgb(127, 141, 151)
    } else if id == RESET {
        RED
    } else {
        INK
    };
    let pressed = rgb(221, 231, 234);
    if id == START {
        color = WHITE;
        let base = if disabled {
            rgb(120, 149, 149)
        } else if title == "停止" {
            RED
        } else {
            ACCENT
        };
        rounded(
            dc,
            bounds,
            if down { rgb(55, 73, 84) } else { base },
            base,
            s(12),
        );
    } else if !top {
        rounded(
            dc,
            bounds,
            if down { pressed } else { WHITE },
            rgb(195, 207, 216),
            s(10),
        );
    } else if down {
        fill(dc, bounds, pressed);
    }
    let icon = match id {
        DEBUG => "\u{e943}",
        DETAILS => "\u{e713}",
        ADJUST => "\u{e7a8}",
        REFRESH => "\u{e72c}",
        RESET_BOX | RESET => "\u{e7a7}",
        EXIT => "\u{e8bb}",
        MINIMIZE => "\u{e921}",
        START if title == "停止" => "\u{e71a}",
        START => "\u{e768}",
        _ => "",
    };
    let plain = matches!(id, EXIT | MINIMIZE);
    let font = unsafe { SendMessageW(h, WM_GETFONT, 0, 0) as HFONT };
    if !icon.is_empty() {
        let center = (bounds.left + bounds.right) / 2;
        let x = if plain {
            center
        } else {
            center - s(title.chars().count() as i32 * 7 + 4)
        };
        unsafe {
            let glyph = CreateFontW(
                -s(if plain { 12 } else { 15 }),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe MDL2 Assets"),
            );
            label(
                dc,
                rect(x - s(11), 0, s(22), bounds.bottom),
                glyph,
                color,
                icon,
                DT_CENTER,
            );
            DeleteObject(glyph);
        }
        bounds.left += s(23);
    }
    if !plain {
        label(dc, bounds, font, color, &title, DT_CENTER);
    }
    if info.itemState & ODS_FOCUS != 0 {
        let mut focus = info.rcItem;
        unsafe {
            InflateRect(&mut focus, -s(4), -s(4));
            DrawFocusRect(dc, &focus);
        }
    }
}
pub(super) fn fit(r: RECT, img: &Image) -> RECT {
    let k = ((r.right - r.left) as f64 / img.width as f64)
        .min((r.bottom - r.top) as f64 / img.height as f64);
    let w = ((img.width as f64 * k) as i32).max(1);
    let h = ((img.height as f64 * k) as i32).max(1);
    rect((r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2, w, h)
}
fn blit(dc: HDC, r: RECT, img: &Image) {
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biWidth = img.width as i32;
    bmi.bmiHeader.biHeight = -(img.height as i32);
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            0,
            0,
            img.width as i32,
            img.height as i32,
            img.pixels.as_ptr().cast(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}
impl App {
    fn paint_preview(&self, p: &Panel, dc: HDC, editing: bool) {
        let bounds = p.area(if editing { BIG } else { PREVIEW });
        fill(dc, bounds, rgb(26, 47, 61));
        let image = if editing {
            self.range_image()
        } else {
            self.range_image().or(self.preview.as_ref())
        };
        let Some(img) = image else {
            let s = if self.ctl.monitor.is_none() {
                "対象ウィンドウを選択してください"
            } else {
                "映像を待っています…"
            };
            label(dc, bounds, p.fonts[0], WHITE, s, DT_CENTER);
            return;
        };
        let r = fit(bounds, img);
        blit(dc, r, img);
        let (a, b) = if editing { self.drag } else { None }.unwrap_or_else(|| {
            let [x, y, u, v] = self
                .options
                .region
                .pixels((r.right - r.left) as u32, (r.bottom - r.top) as u32);
            (
                [r.left + x as i32, r.top + y as i32],
                [r.left + u as i32, r.top + v as i32],
            )
        });
        let mut region = RECT {
            left: a[0].min(b[0]),
            top: a[1].min(b[1]),
            right: a[0].max(b[0]),
            bottom: a[1].max(b[1]),
        };
        unsafe {
            let pen = CreateSolidBrush(rgb(97, 255, 213));
            for _ in 0..p.s(2) {
                FrameRect(dc, &region, pen);
                InflateRect(&mut region, -1, -1);
            }
            DeleteObject(pen);
        }
        if editing {
            let n = p.s(5);
            for x in [region.left, region.right - n] {
                for y in [region.top, region.bottom - n] {
                    fill(dc, rect(x, y, n, n), WHITE);
                }
            }
        }
    }
    pub(super) fn paint(&self, h: HWND, dc: HDC) {
        let p = self.panel(h);
        let [w, hgt] = p.size;
        let txt = |b, idx: usize, c, t: &str| label(dc, p.area(b), p.fonts[idx], c, t, DT_LEFT);
        let block = |b, c| fill(dc, p.area(b), c);
        block([0, 0, w, hgt], BG);
        if h == self.main.h {
            block([0, 0, w, TOP], BAR);
            block([0, TOP, w, 1], LINE);
            for x in [113, 222] {
                block([x, 15, 1, 16], LINE);
            }
            txt([20, 59, 300, 24], 1, INK, "対象ウィンドウ");
            txt([20, 127, 200, 24], 1, INK, "アイテムの使用");
            txt([230, 127, 190, 24], 1, INK, "間隔（ms）");
            block([0, 214, w, 70], BAR);
            block([0, 214, w, 1], LINE);
            let active = self.ctl.active();
            let color = if active {
                rgb(20, 143, 98)
            } else {
                rgb(130, 144, 157)
            };
            rounded(dc, p.area([23, 244, 10, 10]), color, color, p.s(10));
            txt(
                [43, 232, 164, 34],
                1,
                INK,
                if active { "起動中" } else { "停止中" },
            );
        } else if h == self.debug.h {
            txt([16, 10, 140, 30], 1, INK, "画面プレビュー");
            txt([155, 10, 307, 30], 2, MUTED, self.ctl.preview_status());
            self.paint_preview(p, dc, false);
            txt([16, 381, 200, 26], 1, INK, "認識履歴");
        } else if h == self.range.h {
            self.paint_preview(p, dc, true);
            txt([16, 414, 410, 33], 0, MUTED, "ドラッグして字幕を囲む");
        } else {
            for (i, (name, key)) in [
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
                    13 + i as i32 * 37
                } else {
                    363 + (i as i32 - 8) * 37
                };
                if i != 0 && i != 8 {
                    block([16, y - 6, 588, 1], LINE);
                }
                txt([16, y, 160, 26], 0, INK, name);
                txt([178, y, 135, 26], 2, MUTED, key);
            }
            for (i, s) in ["左", "上", "右", "下"].into_iter().enumerate() {
                label(
                    dc,
                    p.area([315 + 74 * i as i32, 268, 66, 21]),
                    p.fonts[2],
                    MUTED,
                    s,
                    DT_CENTER,
                );
            }
            block([0, 322, w, 34], BAR);
            txt([16, 322, 160, 34], 1, INK, "タイムアウト（ms）");
            txt([178, 322, 135, 34], 2, MUTED, "timeouts_ms");
            block([0, 536, w, 1], LINE);
        }
    }
}
