use super::*;
use crate::{
    capture::TEST_TIME,
    ocr::{Ocr, tests::sample},
};
use minecraft_fishing_tool::{fishing::State, subtitle::DEFAULTS};

// This GUI thread doubles as the test game's message receiver. Service its
// queue even when a parallel OCR test makes an individual replay take >5s.
fn pump_receiver() {
    unsafe {
        PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
    }
}
#[test]
fn range_preview_updates_without_ocr_or_keys_and_reports_stale_video() {
    let h = create();
    assert!(!h.is_null());
    let mut app = App::new(h, true);
    app.ctl = Controller::fixture(Target::fixture(h));
    let mut engine = Ocr::new().unwrap();
    let mut feed = |app: &mut App, t, caption| {
        TEST_TIME.set(Some(t));
        app.ctl
            .monitor
            .as_ref()
            .unwrap()
            .inject(&mut engine, sample(caption), 0);
        app.timer();
    };
    app.command_from(h, ADJUST, BN_CLICKED);
    assert!(app.ctl.adjusting);
    feed(&mut app, 2000, "");
    feed(&mut app, 2125, DEFAULTS[0]);
    let frame = &app.ctl.picture.as_ref().unwrap().frame;
    assert!(frame.full);
    assert_eq!(frame.at, 2125);
    assert!(!frame.image.lines().is_empty());
    assert!(app.history.is_empty());
    assert!(!app.ctl.active());
    app.close(app.range.h);
    feed(&mut app, 2250, "");
    assert!(app.ctl.preview_status().contains("文字未検出"));
    feed(&mut app, 2300, DEFAULTS[0]);
    assert!(app.ctl.preview_status().contains("文字を検出"));
    assert!(app.history.contains("◇ 投げ"));
    TEST_TIME.set(Some(2801));
    assert!(app.ctl.preview_status().contains("映像停止"));
    TEST_TIME.set(None);
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}

#[test]
fn direct_start_with_regex_ocr_recast_and_stop() {
    let h = create();
    assert!(!h.is_null());
    let mut app = App::new(h, true);
    assert_eq!(app.options.ocr_interval_ms, 50);
    write(h, OCR_INTERVAL, "100");
    app.command_from(h, OCR_INTERVAL, EN_CHANGE);
    app.flush(true);
    assert_eq!(app.options.ocr_interval_ms, 100);
    write(h, OCR_INTERVAL, "301");
    app.command_from(h, OCR_INTERVAL, EN_CHANGE);
    app.flush(true);
    assert!(app.error.take().unwrap().contains("OCR間隔"));
    assert_eq!(app.options.ocr_interval_ms, 100);
    write(h, OCR_INTERVAL, "50");
    app.command_from(h, OCR_INTERVAL, EN_CHANGE);
    app.flush(true);
    assert!(app.ctl.validation.is_none());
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
    app.ctl = Controller::fixture(Target::fixture(receiver));
    app.hotkey = true;
    app.session = true;
    choose(h, KEY, item_keys().position(|key| key == b'V').unwrap());
    app.command_from(h, KEY, CBN_SELCHANGE);
    let detail = app.detail.h;
    unsafe {
        SendMessageW(control(detail, REGEX), BM_SETCHECK, 1, 0);
    }
    app.command_from(detail, REGEX, BN_CLICKED);
    write(detail, WORD, "(");
    app.command_from(detail, WORD, EN_CHANGE);
    app.command_from(h, START, BN_CLICKED);
    assert!(app.error.take().unwrap().contains("食いつき"));
    assert!(!app.ctl.active());
    write(detail, WORD, "沈(む|んだ)");
    app.command_from(detail, WORD, EN_CHANGE);
    app.command_from(detail, WORD, EN_KILLFOCUS);
    assert!(app.options.use_regex);
    assert!(app.ctl.validation.is_none());
    assert_ne!(unsafe { IsWindowEnabled(control(h, START)) }, 0);
    let mut engine = Ocr::new().unwrap();
    let mut feed = |a: &mut App, t: u64, word: Option<usize>, age: u64| {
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
        a.ctl.poll();
        a.sync();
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
    app.command_from(h, START, BN_CLICKED);
    assert_eq!(
        app.ctl.machine.state,
        State::FirstCast,
        "{}",
        app.ctl.notice
    );
    assert!(receive().is_empty());
    assert_eq!(unsafe { IsWindowEnabled(control(detail, REGEX)) }, 0);
    assert_eq!(unsafe { IsWindowEnabled(control(detail, WORD)) }, 0);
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
        feed(&mut app, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    assert!(
        app.history.contains("◆ 食いつき 遠くで浮きが沈む音"),
        "{}",
        app.history
    );
    feed(&mut app, 12800, Some(2), 0);
    feed(&mut app, 12900, Some(2), 0);
    feed(&mut app, 13399, None, 0);
    assert!(receive().is_empty());
    feed(&mut app, 13400, None, 0);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    feed(&mut app, 13500, Some(0), 0);
    feed(&mut app, 13600, Some(0), 0);
    assert_eq!(app.ctl.machine.cycles, 1);
    assert!(app.history.contains("◆ 投げ 浮きが投げられる"));
    assert!(app.history.contains("◆ 回収 浮きが回収される"));
    app.command_from(h, START, BN_CLICKED);
    assert_eq!(text(control(h, START)), "開始");
    assert!(!app.ctl.active());
    app.command_from(h, START, BN_CLICKED);
    assert!(app.ctl.active());
    feed(&mut app, 13750, None, 0);
    feed(&mut app, 14300, None, 501);
    assert!(!app.ctl.active());
    assert!(app.ctl.notice.contains("映像"));
    assert!(receive().is_empty());
    // Even when neither caption arrives, recast once and resume without another input.
    TEST_TIME.set(Some(15000));
    app.command_from(h, START, BN_CLICKED);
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
        feed(&mut app, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    for t in [16600, 16899] {
        feed(&mut app, t, None, 0);
    }
    assert!(receive().is_empty());
    feed(&mut app, 16900, None, 0);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    for t in [17400, 17701, 18401] {
        feed(&mut app, t, None, 0);
    }
    assert_eq!(app.ctl.machine.state, State::Waiting);
    assert!(app.ctl.notice.contains("投げ字幕"), "{}", app.ctl.notice);
    assert_eq!(app.ctl.machine.cycles, 0);
    app.command_from(h, START, BN_CLICKED);
    assert_eq!(text(control(h, START)), "開始");
    assert!(receive().is_empty());
    // Changed options take effect on the next start without another step.
    write(detail, WORD, "沈む");
    app.command_from(detail, WORD, EN_CHANGE);
    app.flush(true);
    unsafe {
        SendMessageW(control(detail, REGEX), BM_SETCHECK, 0, 0);
    }
    app.command_from(detail, REGEX, BN_CLICKED);
    feed(&mut app, 18500, Some(1), 0);
    assert!(
        app.history
            .lines()
            .next()
            .unwrap()
            .ends_with("◇ 食いつき 遠くで浮きが沈む音")
    );
    app.command_from(h, START, BN_CLICKED);
    assert!(app.ctl.active());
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
        feed(&mut app, t, i, 0);
    }
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    assert_eq!(app.ctl.machine.state, State::Delay);
    feed(&mut app, 19950, Some(3), 0);
    feed(&mut app, 20000, Some(3), 0);
    assert!(!app.ctl.active());
    assert!(app.ctl.notice.contains("破損"));
    assert!(app.history.contains("◆ 破損 アイテムが壊れる"));
    assert!(receive().is_empty());

    // A real OCR frame may contain all three captions across many ticks.
    // Each state takes only its own row. The used bite stays suppressed.
    app.command_from(h, START, BN_CLICKED);
    let mut multi = |a: &mut App, t: u64, labels: &[&str]| {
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
        a.ctl.poll();
        a.sync();
    };
    let all = &DEFAULTS[..3];
    for t in [
        20010, 20060, 20110, 20500, 20860, 20910, 21000, 21400, 21800,
    ] {
        multi(&mut app, t, all);
    }
    assert_eq!(app.ctl.machine.state, State::Waiting);
    assert_eq!(app.ctl.machine.cycles, 1);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP, WM_KEYDOWN, WM_KEYUP]);
    multi(&mut app, 21900, &[DEFAULTS[0], DEFAULTS[2]]);
    multi(&mut app, 22000, all);
    assert!(receive().is_empty());
    multi(&mut app, 22100, &[DEFAULTS[2]]);
    multi(&mut app, 22450, all);
    assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
    app.command_from(h, START, BN_CLICKED);
    assert_eq!(text(control(h, START)), "開始");
    assert!(receive().is_empty());
    app.command_from(app.detail.h, RESET, BN_CLICKED);
    assert_eq!(app.options, Settings::default());
    TEST_TIME.set(None);
    app.hotkey = false;
    app.session = false;
    drop(app);
    unsafe {
        DestroyWindow(receiver);
        DestroyWindow(h);
    }
}
#[test]
fn autosave_linked_fields_and_protect_external_edits() {
    let h = create();
    assert!(!h.is_null());
    let mut app = App::new(h, true);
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
    choose(h, KEY, item_keys().position(|key| key == b'V').unwrap());
    app.command_from(h, KEY, CBN_SELCHANGE);

    expected.key = b'V';
    assert_eq!(
        Settings::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        expected
    );
    let d = app.detail.h;
    assert_eq!(item_keys().nth(selection(d, KEY)), Some(b'V'));
    for (key, name) in [
        (input::LEFT_CLICK, "left_click"),
        (input::RIGHT_CLICK, "right_click"),
    ] {
        choose(d, KEY, item_keys().position(|v| v == key).unwrap());
        app.command_from(d, KEY, CBN_SELCHANGE);
        assert_eq!(selection(d, KEY), selection(h, KEY));
        assert!(std::fs::read_to_string(&path).unwrap().contains(name));
    }
    write(d, OCR_INTERVAL, "195");
    app.command_from(d, OCR_INTERVAL, EN_CHANGE);
    app.command_from(d, OCR_INTERVAL, EN_KILLFOCUS);
    assert_eq!(text(control(h, OCR_INTERVAL)), "195");
    for (id, value) in TIME.into_iter().zip(["100", "200", "300", "400", "500"]) {
        write(d, id, value);
        app.command_from(d, id, EN_CHANGE);
        app.flush(true);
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
    write(d, TIME[1], "0");
    app.command_from(d, TIME[1], EN_CHANGE);
    assert!(!app.flush(false));
    assert_eq!(saved(), expected);
    assert!(!app.flush(true));
    assert_eq!(text(control(d, TIME[1])), "200");
    app.command_from(d, RESET, BN_CLICKED);
    assert_eq!(saved(), Settings::default());
    std::fs::write(&path, "{").unwrap();
    choose(h, KEY, 2);
    app.command_from(h, KEY, CBN_SELCHANGE);
    assert!(app.config_error.is_some());
    assert_eq!(app.options, Settings::default());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}
#[test]
fn hidden_startup() {
    let h = create();
    assert!(!h.is_null());
    let app = App::new(h, true);
    assert_eq!(app.options, Settings::default());
    assert!(!app.ctl.active());
    unsafe {
        assert_eq!(IsWindowVisible(h), 0);
        assert_eq!(IsWindowEnabled(control(h, START)), 0);
        let detail = app.detail.h;
        assert_eq!(text(control(detail, WORD)), DEFAULTS[1]);
        assert_eq!(text(control(h, START)), "開始");
        for id in [
            HISTORY, RESET_BOX, WORD, REGEX, RESET, STOPKEY, DELAY, 110, 111, 118,
        ] {
            assert!(control(h, id).is_null());
        }
        for id in [
            DEBUG,
            DETAILS,
            ADJUST,
            START,
            REFRESH,
            SELECT,
            KEY,
            OCR_INTERVAL,
        ] {
            assert!(!control(h, id).is_null());
        }
        assert!(!control(app.debug.h, HISTORY).is_null());
        assert!(control(app.debug.h, RESET_BOX).is_null());
        assert!(!control(app.range.h, RESET_BOX).is_null());
        assert_eq!(GetWindow(app.range.h, GW_OWNER), h);
        assert_eq!(GetWindow(app.detail.h, GW_OWNER), h);
        assert_eq!(GetWindow(app.debug.h, GW_OWNER), h);
        for id in [
            WORD,
            REGEX,
            KEY,
            SELECT,
            DELAY,
            STOPKEY,
            RESET,
            OCR_INTERVAL,
        ]
        .into_iter()
        .chain(COORD)
        .chain(TIME)
        {
            assert!(!control(detail, id).is_null());
        }
        drop(app);
        DestroyWindow(h);
    }
}

#[test]
fn range_drag_and_reset_affect_only_the_saved_region() {
    let h = create();
    let mut app = App::new(h, true);
    app.ctl = Controller::fixture(Target::fixture(h));
    app.command_from(app.debug.h, ADJUST, BN_CLICKED);
    let mut engine = Ocr::new().unwrap();
    let image = Image {
        width: 320,
        height: 180,
        pixels: vec![0; 320 * 180 * 4],
    };
    app.ctl
        .monitor
        .as_ref()
        .unwrap()
        .inject(&mut engine, image, 0);
    app.timer();
    let r = draw::fit(app.range.area(BIG), app.range_image().unwrap());
    let coord = |x: i32, y: i32| ((y << 16) | x) as isize;
    app.mouse(WM_LBUTTONDOWN, coord(r.right, r.bottom));
    app.mouse(
        WM_LBUTTONUP,
        coord(
            r.left + (r.right - r.left) / 2,
            r.top + (r.bottom - r.top) / 2,
        ),
    );
    let [x, y, rx, by] = app.options.region.0;
    assert!((4950..=5000).contains(&x) && (4950..=5000).contains(&y));
    assert_eq!((rx, by), (10000, 10000));
    assert_eq!(text(control(app.detail.h, COORD[0])), x.to_string());
    assert!(app.ctl.adjusting);
    app.command_from(app.range.h, RESET_BOX, BN_CLICKED);
    assert_eq!(app.options.region, Region::default());
    app.close(app.range.h);
    assert!(!app.ctl.adjusting);
    assert!(!app.ctl.active());
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}
#[test]
fn native_window_commands_sync_without_reentrant_writes() {
    let h = create();
    let mut app = App::new(h, true);
    let d = app.detail.h;
    app.ctl = Controller::fixture(Target::fixture(h));
    app.hotkey = true;
    app.session = true;
    APP.with(|v| *v.borrow_mut() = Some(app));
    unsafe {
        write(d, OCR_INTERVAL, "145");
        SendMessageW(
            d,
            WM_COMMAND,
            (OCR_INTERVAL | (EN_KILLFOCUS << 16)) as usize,
            control(d, OCR_INTERVAL) as LPARAM,
        );
        assert_eq!(text(control(h, OCR_INTERVAL)), "145");
        choose(d, KEY, 0);
        SendMessageW(
            d,
            WM_COMMAND,
            (KEY | (CBN_SELCHANGE << 16)) as usize,
            control(d, KEY) as LPARAM,
        );
        assert_eq!(text(control(h, KEY)), "左クリック");
        for (key, caption) in [
            (START, "停止"),
            (DEBUG, "停止"),
            (DETAILS, "停止"),
            (START, "開始"),
        ] {
            SendMessageW(control(h, key), BM_CLICK, 0, 0);
            assert_eq!(text(control(h, START)), caption);
        }
        let mut app = APP.with(|v| v.borrow_mut().take().unwrap());
        assert_eq!(app.options.key, input::LEFT_CLICK);
        assert!(!app.ctl.active());
        app.session = false;
        app.hotkey = false;
        drop(app);
        DestroyWindow(h);
    }
}

#[test]
fn ocr_interval_reaches_capture_and_survives_reconfiguration() {
    let h = create();
    let mut app = App::new(h, true);
    app.ctl = Controller::fixture(Target::fixture(h));
    let interval = |a: &App| a.ctl.monitor.as_ref().unwrap().interval_ms();
    assert_eq!(interval(&app), 50);
    for (field, value) in [(h, 125), (app.detail.h, 300)] {
        write(field, OCR_INTERVAL, &value.to_string());
        app.command_from(field, OCR_INTERVAL, EN_CHANGE);
        app.command_from(field, OCR_INTERVAL, EN_KILLFOCUS);
        assert_eq!(interval(&app), value);
        app.command_from(h, ADJUST, BN_CLICKED);
        assert!(app.ctl.adjusting);
        app.close(app.range.h);
        assert_eq!(interval(&app), value);
        app.ctl.begin(app.options.clone()).unwrap();
        assert_eq!(interval(&app), value);
        app.ctl.stop("停止");
        assert_eq!(interval(&app), value);
    }
    assert!(app.ctl.set_ocr_interval(301).is_err());
    assert_eq!(interval(&app), 300);
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}

#[test]
fn both_mouse_options_reel_and_recast_on_the_hidden_receiver() {
    let h = create();
    let mut app = App::new(h, true);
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
    let mut engine = Ocr::new().unwrap();
    app.hotkey = true;
    app.session = true;
    for (key, down, up, mask) in [
        (input::LEFT_CLICK, WM_LBUTTONDOWN, WM_LBUTTONUP, 1),
        (input::RIGHT_CLICK, WM_RBUTTONDOWN, WM_RBUTTONUP, 2),
    ] {
        app.ctl = Controller::fixture(Target::fixture(receiver));
        let idx = item_keys().position(|v| v == key).unwrap();
        choose(h, KEY, idx);
        app.command_from(h, KEY, CBN_SELCHANGE);
        assert_eq!(selection(app.detail.h, KEY), idx);
        TEST_TIME.set(Some(1000));
        app.command_from(h, START, BN_CLICKED);
        assert_eq!(text(control(h, START)), "停止");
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
            let monitor = app.ctl.monitor.as_ref().unwrap();
            // Toggling the debug feed cannot invalidate or restart a fishing cycle.
            monitor.debug_preview(t < 1700);
            monitor.inject(&mut engine, sample(caption), 0);
            pump_receiver();
            app.ctl.poll();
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
        assert_eq!(app.ctl.machine.cycles, 1);
        app.command_from(h, START, BN_CLICKED);
        assert_eq!(text(control(h, START)), "開始");
    }
    TEST_TIME.set(None);
    app.session = false;
    app.hotkey = false;
    drop(app);
    unsafe {
        DestroyWindow(receiver);
        DestroyWindow(h);
    }
}

#[test]
fn mouse_choices_are_first_and_all_bindings_roundtrip() {
    let h = create();
    let mut app = App::new(h, true);
    assert_eq!(text(control(h, KEY)), "K");
    assert_eq!(item_keys().count(), 38);
    for (i, key) in item_keys().enumerate() {
        let src = if i % 2 == 0 { h } else { app.detail.h };
        let expected = match i {
            0 => "左クリック".into(),
            1 => "右クリック".into(),
            _ => (key as char).to_string(),
        };
        choose(src, KEY, i);
        app.command_from(src, KEY, CBN_SELCHANGE);
        assert_eq!(text(control(h, KEY)), expected);
        assert_eq!(text(control(app.detail.h, KEY)), expected);
        assert_eq!(
            Settings::from_json(&app.options.to_json().unwrap())
                .unwrap()
                .key,
            key
        );
    }
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}

#[test]
fn window_and_control_layout_matches_baseline() {
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/ui-layout.json")).unwrap();
    let h = create();
    let app = App::new(h, true);
    for (name, panel) in [
        ("main", &app.main),
        ("debug", &app.debug),
        ("range", &app.range),
        ("settings", &app.detail),
    ] {
        let mut actual = serde_json::json!({"size":panel.size});
        if name == "range" {
            actual["preview"] = serde_json::json!(BIG);
        }
        if name == "debug" {
            actual["preview"] = serde_json::json!(PREVIEW);
        }
        for item in &panel.widgets {
            let field = match item.id {
                DEBUG => "debug",
                DETAILS => "settings",
                ADJUST => "range",
                MINIMIZE => "minimize",
                EXIT | HIDE => "close",
                SELECT => "target",
                REFRESH => "refresh",
                KEY => "key",
                OCR_INTERVAL => "interval",
                START => "start",
                HISTORY => "history",
                RESET | RESET_BOX => "reset",
                WORD => "bite_text",
                REGEX => "regex",
                DELAY => "delay",
                STOPKEY => "hotkey",
                150 => "left",
                151 => "top",
                152 => "right",
                153 => "bottom",
                140 => "first_cast",
                141 => "bite",
                142 => "reel",
                143 => "recast",
                144 => "bite_absence",
                _ => panic!("unexpected widget {}", item.id),
            };
            let mut bounds = item.bounds;
            // Win32's combo height includes the popup. Compare the closed field.
            if matches!(item.id, SELECT | KEY | STOPKEY) {
                bounds[3] = 26;
            }
            actual[field] = serde_json::json!(bounds);
        }
        assert_eq!(actual, expected[name], "{name}");
    }
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
}
