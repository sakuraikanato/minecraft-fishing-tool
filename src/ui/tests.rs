use super::*;
use crate::{
    capture::TEST_TIME,
    ocr::{Ocr, tests::sample},
};
use minecraft_fishing_tool::{fishing::State, subtitle::DEFAULTS};

use rune::Runtime;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
    },
    core::w,
};

type Ui = Runtime<Model>;
fn runtime() -> Ui {
    let mut rt = app(false).headless_runtime(MAIN, Env::new(false, 1.));
    rt.frame(0.);
    rt
}
fn click(rt: &mut Ui, key: &str) {
    rt.frame(0.);
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}
fn invoke(rt: &mut Ui, name: &str) {
    rt.update(|s, tx| s.action(name, tx));
}
fn edit(s: &mut Model, i: usize, value: &str) {
    s.drafts[i].replace_text(value);
    s.edited(i);
    s.finish_edit(i);
}
fn history(s: &Model) -> String {
    s.ctl.history.iter().cloned().collect::<Vec<_>>().join("\n")
}
struct Receiver(HWND);
impl Drop for Receiver {
    fn drop(&mut self) {
        TEST_TIME.set(None);
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
fn fixture() -> (Receiver, Ui) {
    let mut rt = runtime();
    let receiver = unsafe {
        CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            800,
            600,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    assert!(!receiver.is_null());

    rt.update(|s, _| {
        s.ctl = Controller::fixture(Target::fixture(receiver));
        s.hotkey = true;
    });
    rt.frame(0.);
    (Receiver(receiver), rt)
}
// This GUI thread doubles as the test game's message receiver. Service its
// queue even when a parallel OCR test makes an individual replay take >5s.
fn pump_receiver() {
    unsafe {
        PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
    }
}

#[test]
fn direct_start_with_regex_ocr_recast_and_stop() {
    let (window, mut rt) = fixture();
    let receiver = window.0;
    assert_eq!(rt.state.options.ocr_interval_ms, 50);
    edit(&mut rt.state, 0, "100");
    assert_eq!(rt.state.options.ocr_interval_ms, 100);
    edit(&mut rt.state, 0, "301");
    assert!(rt.state.error.take().unwrap().contains("OCR間隔"));
    assert_eq!(rt.state.options.ocr_interval_ms, 100);
    edit(&mut rt.state, 0, "50");
    rt.state
        .choose("key", item_keys().position(|k| k == b'V').unwrap());
    invoke(&mut rt, "regex");
    rt.state.drafts[2].replace_text("(");
    rt.state.edited(2);
    invoke(&mut rt, "start");
    assert!(rt.state.error.take().unwrap().contains("食いつき"));
    assert!(!rt.state.ctl.active());
    edit(&mut rt.state, 2, "沈(む|んだ)");
    assert!(rt.state.options.use_regex && rt.state.ready());
    let mut engine = Ocr::new().unwrap();
    let mut feed = |a: &mut Model, t: u64, word: Option<usize>, age: u64| {
        TEST_TIME.set(Some(t));
        let image = sample(word.map_or("", |i| {
            if i == 1 {
                "遠くで浮きが沈む音"
            } else {
                DEFAULTS[i]
            }
        }));
        let monitor = a
            .ctl
            .monitor
            .as_ref()
            .unwrap_or_else(|| panic!("t={t}: {}", a.ctl.notice));
        monitor.inject(&mut engine, image, age);
        pump_receiver();
        a.update_capture();
    };
    let receive = || unsafe {
        let mut msg = MSG::default();
        let mut events = vec![];
        while PeekMessageW(&mut msg, receiver, WM_KEYDOWN, WM_KEYUP, PM_REMOVE) != 0 {
            assert_eq!(msg.wParam, b'V' as usize);
            events.push(msg.message);
        }
        events
    };
    // Start before a preview exists. No preflight key pair is sent.
    TEST_TIME.set(Some(11500));
    invoke(&mut rt, "start");
    assert_eq!(
        rt.state.ctl.machine.state,
        State::FirstCast,
        "{}",
        rt.state.ctl.notice
    );
    assert!(receive().is_empty());
    assert!(!rt.state.writable());

    for (t, i) in [
        (11510, None),
        (11830, None),
        (11900, Some(0)),
        (12000, Some(0)),
        (12100, None),
        (12500, None),
        (12600, Some(1)),
        (12700, Some(1)),
    ] {
        feed(&mut rt.state, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    assert!(
        history(&rt.state).contains("◆ 食いつき 遠くで浮きが沈む音"),
        "{}",
        history(&rt.state)
    );
    feed(&mut rt.state, 12800, Some(2), 0);
    feed(&mut rt.state, 12900, Some(2), 0);
    feed(&mut rt.state, 13399, None, 0);
    assert!(receive().is_empty());
    feed(&mut rt.state, 13400, None, 0);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    feed(&mut rt.state, 13500, Some(0), 0);
    feed(&mut rt.state, 13600, Some(0), 0);
    assert_eq!(rt.state.ctl.machine.cycles, 1);
    assert!(history(&rt.state).contains("◆ 投げ 浮きが投げられる"));
    assert!(history(&rt.state).contains("◆ 回収 浮きが回収される"));
    invoke(&mut rt, "start");
    assert!(!rt.state.ctl.active());
    assert!(!rt.state.ctl.active());
    invoke(&mut rt, "start");
    assert!(rt.state.ctl.active());
    feed(&mut rt.state, 13750, None, 0);
    feed(&mut rt.state, 14300, None, 501);
    assert!(!rt.state.ctl.active());
    assert!(rt.state.ctl.notice.contains("映像"));
    assert!(receive().is_empty());
    rt.state.error.take();
    // Even when neither caption arrives, recast once and resume without another input.
    TEST_TIME.set(Some(15000));
    invoke(&mut rt, "start");
    for (t, i) in [
        (15010, None),
        (15320, None),
        (15400, Some(0)),
        (15500, Some(0)),
        (15600, None),
        (16000, None),
        (16100, Some(1)),
        (16200, Some(1)),
    ] {
        feed(&mut rt.state, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    for t in [16600, 16899] {
        feed(&mut rt.state, t, None, 0);
    }
    assert!(receive().is_empty());
    feed(&mut rt.state, 16900, None, 0);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    for t in [17400, 17701, 18401] {
        feed(&mut rt.state, t, None, 0);
    }
    assert_eq!(rt.state.ctl.machine.state, State::Waiting);
    assert!(
        rt.state.ctl.notice.contains("投げ字幕"),
        "{}",
        rt.state.ctl.notice
    );
    assert_eq!(rt.state.ctl.machine.cycles, 0);
    invoke(&mut rt, "start");
    assert!(!rt.state.ctl.active());
    assert!(receive().is_empty());
    // Changed options take effect on the next start without another step.
    edit(&mut rt.state, 2, "沈む");
    invoke(&mut rt, "regex");
    feed(&mut rt.state, 18500, Some(1), 0);
    assert!(
        history(&rt.state)
            .lines()
            .next()
            .unwrap()
            .ends_with("◇ 食いつき 遠くで浮きが沈む音")
    );
    invoke(&mut rt, "start");
    assert!(rt.state.ctl.active());
    // A break during the delay cancels the upcoming recast without a user rule.
    for (t, i) in [
        (18510, Some(0)),
        (18580, Some(0)),
        (18600, None),
        (19000, None),
        (19100, Some(1)),
        (19200, Some(1)),
        (19300, Some(2)),
        (19400, Some(2)),
    ] {
        feed(&mut rt.state, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    assert_eq!(rt.state.ctl.machine.state, State::Delay);
    feed(&mut rt.state, 19950, Some(3), 0);
    feed(&mut rt.state, 20000, Some(3), 0);
    assert!(!rt.state.ctl.active());
    assert!(rt.state.ctl.notice.contains("破損"));
    assert!(history(&rt.state).contains("◆ 破損 アイテムが壊れる"));
    assert!(receive().is_empty());

    rt.state.error.take();
    // A real OCR frame may contain all three captions across many ticks.
    // Each state takes only its own row. The used bite stays suppressed.
    invoke(&mut rt, "start");
    let mut multi = |a: &mut Model, t: u64, labels: &[&str]| {
        TEST_TIME.set(Some(t));
        let mut image = sample("");
        for &label in labels {
            let row = sample(label);
            image.pixels.extend(row.pixels);
            image.height += row.height;
        }
        a.ctl
            .monitor
            .as_ref()
            .unwrap_or_else(|| panic!("multi t={t}: {}", a.ctl.notice))
            .inject(&mut engine, image, 0);
        pump_receiver();
        a.update_capture();
    };
    let all = &DEFAULTS[..3];
    for t in [
        20010, 20060, 20110, 20500, 20860, 20910, 21000, 21400, 21800,
    ] {
        multi(&mut rt.state, t, all);
    }
    assert_eq!(rt.state.ctl.machine.state, State::Waiting);
    assert_eq!(rt.state.ctl.machine.cycles, 1);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP, WM_KEYDOWN, WM_KEYUP]);
    multi(&mut rt.state, 21900, &[DEFAULTS[0], DEFAULTS[2]]);
    multi(&mut rt.state, 22000, all);
    assert!(receive().is_empty());
    multi(&mut rt.state, 22100, &[DEFAULTS[2]]);
    multi(&mut rt.state, 22450, all);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    invoke(&mut rt, "start");
    assert!(!rt.state.ctl.active());
    assert!(receive().is_empty());
    invoke(&mut rt, "reset");
    assert_eq!(rt.state.options, Settings::default());
    TEST_TIME.set(None);
}
#[test]
fn autosave_linked_fields_and_protect_external_edits() {
    let mut rt = runtime();
    let app = &mut rt.state;
    let dir = std::env::temp_dir().join(format!(
        "mft-ui-{}-{}",
        std::process::id(),
        crate::capture::now()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("config.json");
    let data = r#"{
            "target_window":{"title":"Minecraft 日","pid":321},
            "bite_text":"沈(む|んだ)\\d?", "use_regex":true,
            "use_key":"right_click","stop_hotkey":"Ctrl+Alt+F11",
            "recast_delay_ms":1200,"ocr_interval_ms":175,
            "subtitle_region":[600,3500,7800,9000],
            "timeouts_ms":{"first_cast":12000,"bite":42000,"reel":500,"recast":2100,"bite_absence":450}
        }"#;
    std::fs::write(&path, data).unwrap();
    app.config = Some(ConfigFile::new(path.clone()));
    app.options = app.config.as_mut().unwrap().load().unwrap();
    app.populate();
    app.refresh();
    let mut expected = Settings::from_json(data).unwrap();
    assert_eq!(app.options, expected);
    assert_eq!(app.options.key, 0);
    assert_eq!(app.options.stop, 11);
    assert_eq!(app.options.timeouts_ms.bite, 42000);
    assert!(!app.ctl.active());
    app.choose("key", item_keys().position(|key| key == b'V').unwrap());

    expected.key = b'V';
    assert_eq!(
        Settings::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        expected
    );
    for (key, name) in [
        (input::LEFT_CLICK, "left_click"),
        (input::RIGHT_CLICK, "right_click"),
    ] {
        app.choose("key", item_keys().position(|v| v == key).unwrap());
        assert!(std::fs::read_to_string(&path).unwrap().contains(name));
    }
    edit(app, 1, "195");
    assert_eq!(app.drafts[0].text, "195");
    for (i, value) in ["100", "200", "300", "400", "500"].into_iter().enumerate() {
        edit(app, i + 8, value);
    }
    expected.key = input::RIGHT_CLICK;
    expected.ocr_interval_ms = 195;
    expected.timeouts_ms = minecraft_fishing_tool::fishing::Timeouts {
        first_cast: 100,
        bite: 200,
        reel: 300,
        recast: 400,
        bite_absence: 500,
    };
    let saved = || Settings::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved(), expected);
    app.drafts[9].replace_text("0");
    app.edited(9);
    assert!(!app.flush(false));
    assert_eq!(saved(), expected);
    assert!(!app.flush(true));
    assert_eq!(app.drafts[9].text, "200");
    invoke(&mut rt, "reset");
    let app = &mut rt.state;
    assert_eq!(saved(), Settings::default());
    std::fs::write(&path, "{").unwrap();
    app.choose("key", 2);
    assert!(app.config_error);
    assert_eq!(app.options, Settings::default());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[test]
fn both_mouse_options_reel_and_recast_on_the_hidden_receiver() {
    let (window, mut rt) = fixture();
    let receiver = window.0;
    let mut engine = Ocr::new().unwrap();
    for (key, down, up, mask) in [
        (input::LEFT_CLICK, WM_LBUTTONDOWN, WM_LBUTTONUP, 1),
        (input::RIGHT_CLICK, WM_RBUTTONDOWN, WM_RBUTTONUP, 2),
    ] {
        rt.state.ctl = Controller::fixture(Target::fixture(receiver));
        let idx = item_keys().position(|v| v == key).unwrap();
        click(&mut rt, "key");
        click(&mut rt, &format!("key-{idx}"));
        assert_eq!(rt.state.options.key, key);
        TEST_TIME.set(Some(1000));
        click(&mut rt, "start");
        assert!(rt.state.ctl.active());
        let mut pressed = vec![];
        for (t, caption) in [
            (1010, DEFAULTS[0]),
            (1210, DEFAULTS[1]),
            (1400, DEFAULTS[2]),
            (1710, ""),
            (2010, ""),
            (2100, DEFAULTS[0]),
        ] {
            TEST_TIME.set(Some(t));
            let monitor = rt.state.ctl.monitor.as_ref().unwrap();
            // Toggling the debug feed cannot invalidate or restart a fishing cycle.
            monitor.debug_preview(t < 1700);
            monitor.inject(&mut engine, sample(caption), 0);
            pump_receiver();
            rt.state.ctl.poll();
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, receiver, WM_LBUTTONDOWN, WM_RBUTTONUP, PM_REMOVE) != 0
                {
                    assert_eq!(msg.lParam, 300 << 16 | 400);
                    pressed.push((t, msg.message, msg.wParam));
                }
                assert_eq!(
                    PeekMessageW(&mut msg, receiver, WM_KEYDOWN, WM_KEYUP, PM_REMOVE),
                    0
                );
            }
        }
        assert_eq!(
            pressed,
            [
                (1210, down, mask),
                (1210, up, 0),
                (2010, down, mask),
                (2010, up, 0)
            ]
        );
        assert_eq!(rt.state.ctl.machine.cycles, 1);
        click(&mut rt, "start");
        assert!(!rt.state.ctl.active());
    }
    TEST_TIME.set(None);
}

#[test]
fn hidden_startup() {
    let mut rt = runtime();
    assert!(check_startup());
    assert_eq!(rt.state.options, Settings::default());
    assert!(rt.state.platform.is_none() && rt.state.config.is_none() && !rt.state.ready());
    assert_eq!(rt.state.drafts[2].text, DEFAULTS[1]);
    assert!(rt.shared_window_keys().is_empty());
    for name in ["history", "reset", "bite_text", "regex", "hotkey", "delay"] {
        assert!(rt.find(name).is_none());
    }
    click(&mut rt, "start");
    assert!(!rt.state.ctl.active());
    click(&mut rt, "debug");
    rt.with_window("debug", |w| {
        w.frame(0.);
        assert!(w.find("history").is_some());
        assert!(w.find("reset").is_none());
    })
    .unwrap();
}

#[test]
fn window_and_control_layout_matches_baseline() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/ui-layout.json")).unwrap();
    let (_receiver, mut rt) = fixture();
    let check = |name: &str, w: &mut Ui| {
        w.frame(0.);
        let mut actual = serde_json::json!({});
        for e in w.elements().into_iter().filter(|e| !e.exiting) {
            if let Some(key) = e.key {
                let rect = e.rect.map(|v| v.round() as i32);
                match key.as_str() {
                    "rune-frame" => assert_eq!(rect, [0, 0, 448, 284]),
                    "surface" => actual["size"] = serde_json::json!(&rect[2..]),
                    "status" => assert_eq!(rect, [43, 229, 150, 40]),
                    _ => actual[key] = serde_json::json!(rect),
                }
            }
        }
        assert_eq!(actual, data[name], "{name}");
    };
    check("main", &mut rt);
    for name in ["debug", "settings", "range"] {
        click(&mut rt, name);
        rt.with_window(name, |w| check(name, w)).unwrap();
    }
}

fn value(rt: &Ui, name: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(name))
        .unwrap()
        .label
        .unwrap()
}
#[test]
fn mouse_choices_are_first_and_all_bindings_roundtrip() {
    let mut rt = runtime();
    assert_eq!(value(&rt, "key"), "K");
    click(&mut rt, "settings");
    assert_eq!(item_keys().count(), 38);
    for (i, key) in item_keys().enumerate() {
        let expected = match i {
            0 => "左クリック".into(),
            1 => "右クリック".into(),
            _ => (key as char).to_string(),
        };
        let set = |w: &mut Ui| w.update(|s, _| s.choose("key", i));
        if i % 2 == 0 {
            set(&mut rt);
        } else {
            rt.with_window("settings", set).unwrap();
        }
        rt.frame(0.);
        assert_eq!(value(&rt, "key"), expected);
        rt.with_window("settings", |w| {
            w.frame(0.);
            assert_eq!(value(w, "key"), expected);
        })
        .unwrap();
        assert_eq!(
            Settings::from_json(&rt.state.options.to_json().unwrap())
                .unwrap()
                .key,
            key
        );
    }
}
#[test]
fn native_window_commands_sync_without_reentrant_writes() {
    let (_receiver, mut rt) = fixture();
    click(&mut rt, "settings");
    rt.with_window("settings", |w| {
        click(w, "interval");
        w.update(|s, _| s.drafts[1].set_selection(0, 2));
        w.paste("145");
        w.frame(0.01);
        click(w, "key");
        click(w, "key-0");
    })
    .unwrap();
    rt.frame(0.);
    assert_eq!(rt.state.drafts[0].text, "145");
    assert_eq!(value(&rt, "key"), "左クリック");
    for (name, caption) in [
        ("start", "停止"),
        ("debug", "停止"),
        ("settings", "停止"),
        ("start", "開始"),
    ] {
        click(&mut rt, name);
        assert_eq!(value(&rt, "start"), caption);
    }
    assert_eq!(rt.state.options.key, input::LEFT_CLICK);
    assert!(!rt.state.ctl.active());
    assert_eq!(rt.shared_window_keys().len(), 2);
}
#[test]
fn ocr_interval_reaches_capture_and_survives_reconfiguration() {
    let (_receiver, mut rt) = fixture();
    let interval = |s: &Model| s.ctl.monitor.as_ref().unwrap().interval_ms();
    assert_eq!(interval(&rt.state), 50);
    for (i, value) in [(0, 125), (1, 300)] {
        edit(&mut rt.state, i, &value.to_string());
        assert_eq!(interval(&rt.state), value);
        click(&mut rt, "range");
        assert!(rt.state.ctl.adjusting);
        rt.with_window("range", |w| click(w, "close")).unwrap();
        assert!(!rt.state.ctl.adjusting);
        assert_eq!(interval(&rt.state), value);
        click(&mut rt, "start");
        assert!(rt.state.ctl.active());
        assert_eq!(interval(&rt.state), value);
        click(&mut rt, "start");
        assert_eq!(interval(&rt.state), value);
    }
    assert!(rt.state.ctl.set_ocr_interval(301).is_err());
    assert_eq!(interval(&rt.state), 300);
}
#[test]
fn range_preview_updates_without_ocr_or_keys_and_reports_stale_video() {
    let (_receiver, mut rt) = fixture();
    let mut engine = Ocr::new().unwrap();
    let mut feed = |s: &mut Model, t, caption| {
        TEST_TIME.set(Some(t));
        s.ctl
            .monitor
            .as_ref()
            .unwrap()
            .inject(&mut engine, sample(caption), 0);
        s.update_capture();
    };
    click(&mut rt, "range");
    assert!(rt.state.ctl.adjusting);
    feed(&mut rt.state, 2000, "");
    feed(&mut rt.state, 2125, DEFAULTS[0]);
    let frame = &rt.state.ctl.picture.as_ref().unwrap().frame;
    assert!(frame.full && frame.at == 2125 && !frame.image.lines().is_empty());
    assert!(rt.state.image_size.is_some());
    assert!(rt.state.ctl.history.is_empty() && !rt.state.ctl.active());
    rt.with_window("range", |w| click(w, "close")).unwrap();
    feed(&mut rt.state, 2250, "");
    assert!(rt.state.ctl.preview_status().contains("文字未検出"));
    feed(&mut rt.state, 2300, DEFAULTS[0]);
    assert!(rt.state.ctl.preview_status().contains("文字を検出"));
    assert!(history(&rt.state).contains("◇ 投げ"));
    TEST_TIME.set(Some(2801));
    assert!(rt.state.ctl.preview_status().contains("映像停止"));
}
#[test]
fn range_drag_and_reset_affect_only_the_saved_region() {
    let (_receiver, mut rt) = fixture();
    click(&mut rt, "debug");
    rt.with_window("debug", |w| click(w, "range")).unwrap();
    let mut engine = Ocr::new().unwrap();
    rt.update(|s, _| {
        s.ctl.monitor.as_ref().unwrap().inject(
            &mut engine,
            Image {
                width: 320,
                height: 180,
                pixels: vec![0; 320 * 180 * 4],
            },
            0,
        );
        s.update_capture();
    });
    rt.with_window("range", |w| {
        w.frame(0.);
        let (x, y) = w.find("image").unwrap();
        w.pointer_down(x, y);
        w.pointer_move(x - 100., y - 60.);
        w.cancel_pointer();
        w.frame(0.01);
        assert_eq!(w.state.options.region, Region::default());
        w.pointer_down(x, y);
        w.pointer_move(x + 350., y + 200.);
        w.pointer_up(x + 350., y + 200.);
        w.frame(0.01);
        let [l, t, r, b] = w.state.options.region.0;
        assert!(
            (4950..=5050).contains(&l) && (4950..=5050).contains(&t),
            "{l} {t}"
        );
        assert_eq!((r, b), (10000, 10000));
        assert_eq!(w.state.drafts[4].text, l.to_string());
        assert!(w.state.ctl.adjusting);
        click(w, "reset");
        assert_eq!(w.state.options, Settings::default());
        click(w, "close");
    })
    .unwrap();
    assert!(!rt.state.ctl.adjusting && !rt.state.ctl.active());
}
#[test]
fn emergency_and_lock_cancel_automation_without_auto_restart() {
    let (_receiver, mut rt) = fixture();
    for event in [Event::Emergency, Event::Locked] {
        click(&mut rt, "start");
        assert!(rt.state.ctl.active());
        rt.update(|s, _| s.event(event));
        assert!(!rt.state.ctl.active());
        if event == Event::Locked {
            click(&mut rt, "start");
            assert!(!rt.state.ctl.active());
            rt.update(|s, _| s.event(Event::Unlocked));
            assert!(rt.state.ready() && !rt.state.ctl.active());
        }
    }
}

#[test]
fn picker_scroll_and_duplicate_window_identity() {
    let (window, mut rt) = fixture();
    let first = Target::fixture(window.0);
    let mut second = first.clone();
    second.pid += 1;
    let pid = second.pid;
    rt.update(|s, _| {
        s.targets = vec![first, second];
        s.refresh();
    });
    click(&mut rt, "target");
    click(&mut rt, "target-2");
    assert_eq!(
        rt.state.options.target_window.as_ref().unwrap().pid,
        Some(pid)
    );
    assert_eq!(rt.state.selected, Some(1));
    click(&mut rt, "key");
    rt.update(|_, tx| tx.scroll_into_view("key-37"));
    for _ in 0..45 {
        rt.frame(0.02);
    }
    click(&mut rt, "key-37");
    assert_eq!(rt.state.options.key, b'9');
    click(&mut rt, "key");
    click(&mut rt, "key-1");
    assert_eq!(rt.state.options.key, input::RIGHT_CLICK);
}

#[test]
fn japanese_ime_preedit_and_debounced_save() {
    use rune::Ime;
    let mut rt = runtime();
    click(&mut rt, "settings");
    rt.with_window("settings", |w| {
        click(w, "bite_text");
        w.update(|s, _| {
            let text = &mut s.drafts[2];
            text.set_selection(0, text.text.len());
        });
        w.ime(Ime::Preedit("しずむ".into(), None, Vec::new()));
        w.frame(0.02);
        assert!(w.state.drafts[2].is_composing());
        assert_eq!(w.state.options.bite, DEFAULTS[1]);
        w.ime(Ime::Commit("沈む".into()));
        w.frame(0.02);
        assert_eq!(w.state.drafts[2].text, "沈む");
    })
    .unwrap();
    assert_eq!(rt.state.options.bite, DEFAULTS[1]);
    rt.state.pending.as_mut().unwrap().1 -= Duration::from_millis(501);
    rt.update(|s, tx| {
        s.poll(tx);
    });
    assert_eq!(rt.state.options.bite, "沈む");
}
