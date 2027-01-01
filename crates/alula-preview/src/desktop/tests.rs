use super::*;
#[test]
#[ignore = "requires Windows desktop and WebView2"]
#[allow(deprecated)]
fn native_preview() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use winit::{
        event_loop::EventLoop,
        platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    };
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!(
        "http://{}/preview?secret=hidden",
        server.local_addr().unwrap()
    );
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = server.accept() {
            let mut buf = [0; 4096];
            let _ = stream.read(&mut buf);
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<button id='save' style='width:200px;height:80px'>Save</button>");
        }
    });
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
                    browser.pick(Some(Mode::Element));
                    step = 1;
                    browser.page.evaluate_script("const shield=document.documentElement.lastElementChild;shield.setPointerCapture=()=>{};for(const type of ['pointerdown','pointerup'])shield.dispatchEvent(new PointerEvent(type,{clientX:40,clientY:30}))").unwrap();
                }
                Event::Selection(id, detail, clip) if id == browser.epoch() => {
                    assert!(detail.contains(if step == 1 {
                        "Save"
                    } else {
                        "xywh=20,30,100,50"
                    }));
                    crop = Some(clip.unwrap());
                    browser.capture();
                }
                Event::Capture(id, data) if id == browser.epoch() => {
                    assert!(crate::Picture::capture(&data, crop.take()).is_some());
                    if step == 2 {
                        return;
                    }
                    browser.pick(Some(Mode::Region));
                    step = 2;
                    browser.page.evaluate_script("{const el=document.documentElement.lastElementChild;el.setPointerCapture=()=>{};el.dispatchEvent(new PointerEvent('pointerdown',{clientX:20,clientY:30}));el.dispatchEvent(new PointerEvent('pointerup',{clientX:120,clientY:80}))}").unwrap();
                }
                _ => {}
            }
        }
    }
    panic!("preview stalled at {step}");
}
