use super::*;
#[test]
#[ignore = "requires Windows desktop and WebView2"]
#[allow(deprecated)]
fn native_preview() {
    use std::{
        fs,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use winit::{
        event_loop::EventLoop,
        platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    };
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::create_dir(root.join("docs")).unwrap();
    let page = root.join("docs/preview file.html");
    fs::write(
        &page,
        "<button id='save'></button><script src='../app.js'></script>",
    )
    .unwrap();
    fs::write(root.join("app.js"), "const button = document.querySelector('button'); button.textContent='Save'; button.style='width:200px;height:80px';").unwrap();
    let (_site, url) = crate::Site::open(root, &page).unwrap();
    let url = format!("{url}?secret=hidden");
    let mut events = EventLoop::builder().with_any_thread(true).build().unwrap();
    let window = events
        .create_window(
            Window::default_attributes()
                .with_inner_size(LogicalSize::new(840, 600))
                .with_title("Preview test"),
        )
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let mut browser = Browser::new(&window, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    browser.navigate(&url);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut step = 0;
    let mut crop = None;
    while Instant::now() < deadline {
        browser.arrange([0., 0., 840., 600.]);
        events.pump_events(Some(Duration::from_millis(25)), |_, _| {});
        for event in rx.try_iter() {
            match event {
                Event::Loaded(id, url) if step == 0 && id == browser.epoch() => {
                    assert!(!url.contains("hidden"));
                    browser.arrange([0., 0., 840., 600.]);
                    browser.pick(Some(Mode::Element), 1);
                    step = 1;
                    browser.page.evaluate_script("const shield=document.documentElement.lastElementChild;shield.setPointerCapture=()=>{};for(const type of ['pointerdown','pointerup'])shield.dispatchEvent(new PointerEvent(type,{clientX:40,clientY:30}))").unwrap();
                }
                Event::Selection(id, detail, clip) if id == browser.epoch() => {
                    assert!(detail.contains(match step {
                        1 => "Save",
                        2 => "xywh=20,30,100,50",
                        3 => "pen",
                        4 => "label",
                        _ => unreachable!(),
                    }));
                    crop = Some(clip.unwrap());
                    browser.capture();
                }
                Event::Capture(id, data) if id == browser.epoch() => {
                    assert!(crate::Picture::capture(&data, crop.take()).is_some());
                    if step == 3 {
                        let image = crate::snapshot(&data).unwrap();
                        assert!(
                            image
                                .pixels()
                                .any(|p| p[0] > 180 && p[1] < 110 && p[2] < 110)
                        );
                    }
                    if step == 4 {
                        return;
                    }
                    browser.marks(&[], true);
                    let mode = [Mode::Region, Mode::Pen, Mode::Label][step - 1];
                    step += 1;
                    browser.pick(Some(mode), step as u64);
                    browser.page.evaluate_script("{const el=document.documentElement.lastElementChild;el.setPointerCapture=()=>{};el.dispatchEvent(new PointerEvent('pointerdown',{clientX:20,clientY:30}));el.dispatchEvent(new PointerEvent('pointerup',{clientX:120,clientY:80}))}").unwrap();
                }
                _ => {}
            }
        }
    }
    panic!("preview stalled at {step}");
}
