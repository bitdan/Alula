use super::*;

#[test]
fn draft_accepts_only_explicit_bounded_images() {
    let msg = json!({"value":"change title","images":[]});
    assert!(matches!(draft(&msg),Some(Action::Draft(_,pics)) if pics.is_empty()));
    assert!(draft(&json!({"value":"","images":[]})).is_none());
    assert!(draft(&json!({"value":"test","images":["bm90IGFuIGltYWdl"]})).is_none());
    assert!(draft(&json!({"value":"test","images":vec!["/9j/";5]})).is_none());
}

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
    let mut browser = Browser::new(&window, false, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    browser.navigate(&url);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut step = 0;
    while Instant::now() < deadline {
        browser.arrange([0., 0., 840., 600.]);
        events.pump_events(Some(Duration::from_millis(25)), |_, _| {});
        for event in rx.try_iter() {
            let loaded = matches!(&event,Event::Loaded(_,url) if url.starts_with("http://127."));
            let ready = matches!(&event,Event::Control(s) if s.contains(r#""expand","value":"1""#));
            if let Some(Action::Draft(text, images)) = browser.handle(event) {
                assert!(
                    text.contains("Save")
                        && text.contains("make bigger")
                        && !text.contains("hidden"),
                    "{text}"
                );
                assert!(text.contains("xywh=20,30,100,50"), "{text}");
                assert_eq!(images.len(), 2);
                return;
            }
            if step == 0 && loaded {
                step = 1;

                browser
                    .bar
                    .evaluate_script("document.getElementById('clip').checked=true;document.getElementById('element').click()")
                    .unwrap();
            } else if step == 1 && browser.picking.get() {
                step = 2;
                browser.page.evaluate_script("const shield=document.documentElement.lastElementChild;shield.setPointerCapture=()=>{};for(const type of ['pointerdown','pointerup'])shield.dispatchEvent(new PointerEvent(type,{clientX:40,clientY:30}))").unwrap();
            } else if step == 2 && ready {
                step = 3;
                browser
                    .bar
                    .evaluate_script("document.getElementById('note').value='make bigger';document.getElementById('add').click();document.getElementById('region').click()")
                    .unwrap();
            } else if step == 3 && browser.picking.get() {
                step = 4;
                browser.page.evaluate_script("{const el=document.documentElement.lastElementChild;el.setPointerCapture=()=>{};el.dispatchEvent(new PointerEvent('pointerdown',{clientX:20,clientY:30}));el.dispatchEvent(new PointerEvent('pointerup',{clientX:120,clientY:80}))}").unwrap();
            } else if step == 4 && ready {
                step = 5;
                browser.bar.evaluate_script("document.getElementById('note').value='adjust region';document.getElementById('draft').click()").unwrap();
            }
        }
    }
    panic!("preview stalled at {step}");
}
