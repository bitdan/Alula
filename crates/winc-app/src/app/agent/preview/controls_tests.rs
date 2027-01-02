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
    fn pick(&self, _: Option<Mode>, _: u64) {}
    fn marks(&self, _: &[u64], _: bool) {}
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
fn preview_html_requires_a_project_and_ignores_stale_dialog_results() {
    let (mut app, _) = preview(false);
    press(&mut app, Hit::OpenHtml);
    assert_eq!(
        app.agent.preview.as_ref().unwrap().status,
        t!("agent-preview-html-project")
    );
    let project = tempfile::tempdir().unwrap();
    let page = project.path().join("index.html");
    std::fs::write(&page, "<button>Save</button>").unwrap();
    app.editor.open_folder(project.path()).unwrap();
    app.agent.preview.as_mut().unwrap().target = app.preview_target();
    app.preview_html(2, &page);
    assert!(app.agent.preview.as_ref().unwrap().site.is_none());
    app.preview_html(1, &page);
    let p = app.agent.preview.as_mut().unwrap();
    assert!(p.site.is_some());
    p.navigate("file:///invalid");
    assert!(p.site.is_some());
    p.navigate("http://localhost:5173/");
    assert!(p.site.is_none());
}

#[cfg(windows)]
#[test]
fn browser_tab_survives_source_switch_and_confirms_close() {
    let (mut app, bounds) = preview(false);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page.HTML");
    std::fs::write(&path, "<p>Hello</p>").unwrap();
    app.editor.open_folder(dir.path()).unwrap();
    app.sync_agent_folder();
    let index = app.editor.open_page("Browser");
    let id = app.editor.documents[index].id;
    let target = app.preview_target();
    let p = app.agent.preview.as_mut().unwrap();
    p.doc = Some(id);
    p.target = target;
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().push_for_test(
        crate::app::agent::chat::EntryKind::Agent,
        "Open `page.HTML`",
    );
    paint(&mut app);
    paint(&mut app);
    let rect = app.agent.view.seen_refs[0].0;
    let (x, y) = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
    app.pointer.mouse = (x, y);
    assert!(app.click_agent_chat(x, y));
    app.release_agent_text();
    while app
        .editor
        .active()
        .is_some_and(winc_editor::Document::is_pending)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_loads();
    }
    assert!(app.preview_shown());
    assert!(app.agent.preview.as_ref().unwrap().site.is_some());
    let source = app
        .editor
        .tabs()
        .iter()
        .position(|d| d.path.as_ref() == Some(&path))
        .unwrap();
    app.activate_tab(source);
    paint(&mut app);
    assert_eq!(bounds.get(), [0.; 4]);
    let tab = app.tab_index(id).unwrap();
    app.activate_tab(tab);
    press(&mut app, Hit::Annotate);
    press(&mut app, Hit::Pick(Mode::Label));
    app.preview_event(1, Event::Selection(7, "label".into(), None));
    app.edit_field(|f| f.insert("Move the title"));
    press(&mut app, Hit::Save);
    app.close_tab(tab);
    press(&mut app, Hit::Cancel);
    assert_eq!(app.agent.preview.as_ref().unwrap().items.len(), 1);
    press(&mut app, Hit::Undo);
    app.close_tab(tab);
    assert!(app.agent.preview.is_none());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
}

#[test]
fn comment_snapshot_is_not_an_attachment_by_default() {
    let (mut app, _) = preview(false);
    press(&mut app, Hit::Annotate);
    press(&mut app, Hit::Pick(Mode::Pen));
    app.preview_event(1, Event::Selection(7, "pen".into(), Some([0.1; 4])));
    let panel = app.agent.preview.as_ref().unwrap();
    assert!(matches!(
        panel.pending,
        Some(PendingCapture::Comment { attachment: None })
    ));
    assert!(!panel.enabled(Hit::Notes));
}

#[test]
fn toolbar_uses_editor_fields_and_keeps_the_web_page_below_the_controls() {
    let (mut app, bounds) = preview(true);
    press(&mut app, Hit::Address);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::PreviewAddress));
    app.edit_field(|f| f.insert("http://localhost:5173/"));
    press(&mut app, Hit::Go);
    press(&mut app, Hit::More);
    press(&mut app, Hit::Width);
    press(&mut app, Hit::SetWidth(390));
    press(&mut app, Hit::Annotate);
    press(&mut app, Hit::Pick(Mode::Element));
    app.preview_event(1, Event::Selection(6, "stale".into(), None));
    assert!(!app.agent.preview.as_ref().unwrap().expanded);
    app.preview_event(1, Event::Selection(7, "form > button.submit".into(), None));
    assert_eq!(app.focus, Focus::Agent(AgentFocus::PreviewNote));
    app.edit_field(|f| f.insert("Align the button"));
    press(&mut app, Hit::Save);
    press(&mut app, Hit::Notes);
    press(&mut app, Hit::Edit(0));
    shoot_if_asked(&mut app, "preview-annotations");
    let panel = app.agent.preview.as_ref().unwrap();
    assert_eq!(panel.text.text(), "Align the button");
    assert_eq!(panel.current.facts, "form > button.submit");
    let [_, y, w, h] = bounds.get();
    assert_eq!(w, 390.);
    assert!(
        h > 0.
            && panel
                .hits
                .iter()
                .all(|(r, _)| r.bottom() <= y || r.y >= y + h)
    );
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
    press(&mut app, Hit::Annotate);
    press(&mut app, Hit::Notes);
    press(&mut app, Hit::Text);
    app.edit_field(|f| f.insert("Test"));
    press(&mut app, Hit::Save);
    press(&mut app, Hit::Notes);
    press(&mut app, Hit::Delete(0));
    assert!(app.agent.preview.as_ref().unwrap().items.is_empty());
    app.bars.find.open = true;
    paint(&mut app);
    assert_eq!(bounds.get(), [0.; 4]);
    assert!(app.agent.preview.as_ref().unwrap().hits.is_empty());
}
