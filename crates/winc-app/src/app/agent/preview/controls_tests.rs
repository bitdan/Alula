use super::*;
use crate::app::snapshot::{blank_app, click, paint, shoot_if_asked};
use std::{cell::Cell, rc::Rc};

struct TestPage(Rc<Cell<[f32; 4]>>);
impl Page for TestPage {
    fn arrange(&mut self, area: [f32; 4]) {
        self.0.set(area);
    }
    fn epoch(&self) -> u64 {
        7
    }
    fn url(&self) -> Option<String> {
        Some("http://localhost:5173/".into())
    }
    fn navigate(&self, raw: &str) -> bool {
        alula_preview::local_url(raw).is_some()
    }
    fn reload(&self) {}
    fn history(&self, _: bool) {}
    fn focus_editor(&self) {}
    fn pick(&self, _: Option<Mode>) {}
    fn capture(&self) {}
}
fn preview(dark: bool) -> (App, Rc<Cell<[f32; 4]>>) {
    let mut app = blank_app(dark);
    let bounds = Rc::new(Cell::new([0.; 4]));
    app.agent.preview = Some(Panel::new(
        1,
        app.preview_target(),
        None,
        Box::new(TestPage(bounds.clone())),
    ));
    (app, bounds)
}
fn press(app: &mut App, hit: Hit) {
    paint(app);
    let p = app.agent.preview.as_ref().unwrap();
    let (r, _) = p
        .hits
        .iter()
        .find(|(_, h)| *h == hit)
        .unwrap_or_else(|| panic!("missing {hit:?}: {:?}", p.hits));
    let point = (r.x + r.w / 2., r.y + r.h / 2.);
    click(app, point);
}

#[test]
fn toolbar_uses_editor_fields_and_keeps_the_web_page_below_the_controls() {
    let (mut app, bounds) = preview(true);
    press(&mut app, Hit::Address);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::PreviewAddress));
    app.edit_field(|f| f.insert("http://localhost:5173/"));
    press(&mut app, Hit::Go);
    press(&mut app, Hit::Width);
    press(&mut app, Hit::SetWidth(390));
    press(&mut app, Hit::Pick(Mode::Element));
    app.preview_event(1, Event::Selection(6, "stale".into(), None));
    assert!(!app.agent.preview.as_ref().unwrap().expanded);
    app.preview_event(1, Event::Selection(7, "form > button.submit".into(), None));
    assert_eq!(app.focus, Focus::Agent(AgentFocus::PreviewNote));
    app.edit_field(|f| f.insert("Align the button"));
    press(&mut app, Hit::Save);
    press(&mut app, Hit::Edit(0));
    shoot_if_asked(&mut app, "preview-annotations");
    let panel = app.agent.preview.as_ref().unwrap();
    assert_eq!(panel.text.text(), "Align the button");
    assert_eq!(panel.current.facts, "form > button.submit");
    let [_, y, w, h] = bounds.get();
    assert_eq!(w, 390.);
    assert!(h > 0. && panel.hits.iter().all(|(r, _)| r.bottom() <= y));
    press(&mut app, Hit::Close);
    press(&mut app, Hit::Cancel);
    assert!(app.agent.preview.is_some());
    press(&mut app, Hit::Close);
    press(&mut app, Hit::Confirm);
    assert!(app.agent.preview.is_none());
}

#[test]
fn unarmed_page_cannot_change_notes_and_hidden_page_loses_its_bounds() {
    let (mut app, bounds) = preview(false);
    app.preview_event(1, Event::Selection(7, "unexpected".into(), None));
    assert!(app.agent.preview.as_ref().unwrap().current.facts.is_empty());
    press(&mut app, Hit::Notes);
    press(&mut app, Hit::Text);
    app.edit_field(|f| f.insert("Test"));
    press(&mut app, Hit::Save);
    press(&mut app, Hit::Delete(0));
    assert!(app.agent.preview.as_ref().unwrap().items.is_empty());
    app.bars.find.open = true;
    paint(&mut app);
    assert_eq!(bounds.get(), [0.; 4]);
    assert!(app.agent.preview.as_ref().unwrap().hits.is_empty());
}
