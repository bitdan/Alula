//! 实验性的 thread/prediction/request 只发一次；响应不是建议，建议另由通知送来。
use super::{Event, Handled, Json, Pending, Session};

#[derive(Debug, Default)]
pub(super) struct Prediction {
    turn: Option<String>,
    requested: bool,
}

impl Prediction {
    pub(super) fn finished(&mut self, turn: &Json, status: &str) {
        self.requested = false;
        self.turn = turn
            .get("id")
            .and_then(Json::as_str)
            .filter(|id| {
                !id.is_empty()
                    && status == "completed"
                    && turn.get("error").is_none_or(|v| *v == Json::Null)
            })
            .map(str::to_owned);
    }
}

impl Session {
    pub(super) fn predict(&mut self) -> Option<String> {
        if self.busy() || self.prediction.requested {
            return None;
        }
        let params = Json::object([
            ("threadId", Json::String(self.thread.clone()?)),
            ("sourceTurnId", Json::String(self.prediction.turn.clone()?)),
        ]);
        self.prediction.requested = true;
        Some(self.request("thread/prediction/request", params, Pending::Prediction))
    }

    pub(super) fn predicted(&mut self, params: &Json, out: &mut Handled) {
        if !self.prediction.requested
            || self.busy()
            || params.get("threadId").is_none()
            || params.get("sourceTurnId").and_then(Json::as_str) != self.prediction.turn.as_deref()
        {
            return;
        }
        self.prediction = Prediction::default();
        if let Some(result) = params.get("result")
            && result.get("type").and_then(Json::as_str) == Some("completed")
            && let Some(text) = result.get("text").and_then(Json::as_str)
        {
            out.events.push(Event::Suggestion(text.into()));
        }
    }
}

#[test]
fn only_requested_turn_can_suggest() {
    let mut session = Session {
        thread: Some("t".into()),
        ..Session::default()
    };
    let done = r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"1","status":"completed"}}}"#;
    let update = r#"{"method":"thread/prediction/updated","params":{"threadId":"t","sourceTurnId":"1","result":{"type":"completed","text":"Explain the tests"}}}"#;
    assert!(session.handle(done).send.is_empty());
    assert!(session.handle(update).events.is_empty());
    assert!(
        session
            .predict()
            .unwrap()
            .contains("thread/prediction/request")
    );
    assert!(session.predict().is_none());
    assert!(session.handle(&update.replace('1', "0")).events.is_empty());
    assert_eq!(
        session.handle(update).events,
        [Event::Suggestion("Explain the tests".into())]
    );
    assert!(session.handle(update).events.is_empty());
}
