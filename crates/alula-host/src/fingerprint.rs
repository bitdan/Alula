//! Compare independent read-only Agent replies against the local Dubias bank.
use std::time::Duration;

use alula_agent::chat::{Backend, ModelInfo};
use lmfpd::{Analysis, Decision, Detector, Output};
use winc_i18n::t;

use crate::oneshot::{AskError, OneShot};

/// A catalog entry including the exact provider-specific model ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// Agent to launch.
    pub backend: Backend,
    /// Model ID sent to the Agent, including any provider prefix.
    pub id: String,
    /// Original label from the catalog.
    pub name: String,
}

impl Route {
    /// Snapshot a menu entry before starting any background work.
    pub fn new(backend: Backend, model: &ModelInfo) -> Self {
        Self {
            backend,
            id: model.id.clone(),
            name: model.name.clone(),
        }
    }

    /// Display aliases such as "GPT-6.3 Astra · INWO" never go on the wire.
    pub fn group(&self) -> String {
        normalize(if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        })
    }
}

fn normalize(name: &str) -> String {
    let base = name.split('·').next().unwrap_or_default();
    base.chars()
        .filter(|c| c.is_alphanumeric() || *c == '.')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Local comparison, without retaining the raw model replies.
#[derive(Clone, Debug)]
pub struct Report {
    /// Localized interpretation of the available evidence.
    pub status: String,
    /// Best three bank candidates, with closed-set probabilities when calibrated.
    pub ranked: Vec<String>,
    /// Terminal digit frequencies for the same challenges, independent of bank coverage.
    digits: Option<[f64; 10]>,
}

impl Report {
    /// Total variation distance between last-digit distributions, in 0..=1.
    pub fn distance(&self, other: &Self) -> Option<f64> {
        Some(
            self.digits?
                .iter()
                .zip(other.digits?)
                .map(|(a, b)| (a - b).abs())
                .sum::<f64>()
                / 2.0,
        )
    }
}

fn summarize(route: &Route, result: &Analysis, outputs: &[Output]) -> Report {
    let key = route.group();
    let position = result.results.iter().position(|r| {
        !key.is_empty()
            && (normalize(&r.display_name) == key
                || normalize(&r.model) == key
                || normalize(&r.model) == normalize(&route.id))
    });
    let status = if result.results.is_empty() || result.used_outputs != outputs.len() {
        t!("fp-insufficient")
    } else if position.is_none() {
        t!("fp-unknown")
    } else if result.decision != Decision::Scored || result.probability.is_none_or(|p| p < 0.9) {
        t!("fp-tentative")
    } else if position == Some(0) {
        t!("fp-match")
    } else {
        t!("fp-different")
    };
    let ranked = result
        .results
        .iter()
        .take(3)
        .map(|r| {
            r.probability.map_or_else(
                || r.display_name.clone(),
                |p| format!("{}  {:.1}%", r.display_name, p * 100.0),
            )
        })
        .collect();
    let mut digits = [0.0; 10];
    let mut count = 0;
    if !result.results.is_empty() && result.used_outputs == outputs.len() {
        for output in outputs {
            for n in lmfpd::parse_numbers(&output.text)
                .into_iter()
                .take(output.expected_count as usize)
            {
                digits[(n % 10) as usize] += 1.0;
                count += 1;
            }
        }
    }
    Report {
        status: status.into(),
        ranked,
        digits: (count > 0).then(|| digits.map(|n| n / f64::from(count))),
    }
}

/// One route's report or a localized failure.
pub type Outcome = Result<Report, String>;

/// Use one shared challenge set for the whole batch. A route failure does not
/// invalidate successful neighbors. No agent credentials go to the detector.
pub fn run(
    mut agent: OneShot,
    routes: &[Route],
    rounds: usize,
    cancelled: impl Fn() -> bool,
    mut publish: impl FnMut(&Route, Outcome),
) {
    if cancelled() || routes.is_empty() {
        return;
    }
    let setup = lmfpd::generate_challenges(rounds).and_then(|questions| {
        Detector::load(&lmfpd::LoadOptions::default()).map(|detector| (questions, detector))
    });
    for route in routes {
        if cancelled() {
            break;
        }
        let outcome = (|| {
            let (questions, detector) =
                setup.as_ref().map_err(|_| t!("fp-bank-error").to_owned())?;
            if route.backend != agent.backend || route.id.trim().is_empty() {
                return Err(t!("fp-route-error").into());
            }
            if routes
                .iter()
                .any(|r| r.id == route.id && r.name != route.name)
            {
                return Err(t!("fp-unavailable").into());
            }
            agent.settings.model = Some(route.id.clone());
            agent.settings.effort = None;
            let mut outputs = Vec::new();
            for q in questions {
                if cancelled() {
                    return Err(t!("fp-cancelled").into());
                }
                let text = agent
                    .ask_read_only(q.prompt.clone(), Duration::from_secs(180), &cancelled)
                    .map_err(|e| match e {
                        AskError::Cancelled => t!("fp-cancelled").into(),
                        AskError::NotReadOnly => t!("fp-readonly").into(),
                        AskError::Failed(message) => message,
                    })?;
                outputs.push(Output {
                    text,
                    expected_count: q.expected_count,
                });
            }
            detector
                .analyze(&outputs, false)
                .map(|result| summarize(route, &result, &outputs))
                .map_err(|_| t!("fp-analysis-error").to_owned())
        })();
        if cancelled() {
            break;
        }
        publish(route, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Uses real Codex quota. Set ALULA_CHECK_MODELS to comma-separated route IDs."]
    fn live_routes() {
        let backend = Backend::Codex;
        let ids = std::env::var("ALULA_CHECK_MODELS").unwrap();
        let routes: Vec<_> = ids
            .split(',')
            .map(|id| Route {
                backend,
                id: id.into(),
                name: id.rsplit('/').next().unwrap().into(),
            })
            .collect();
        let agent = OneShot {
            backend,
            settings: Default::default(),
            program: None,
        };
        let mut reports = Vec::new();
        run(
            agent,
            &routes,
            1,
            || false,
            |r, result| {
                eprintln!("{} {result:?}", r.id);
                if let Ok(report) = result {
                    reports.push(report);
                }
            },
        );
        assert_eq!(reports.len(), routes.len());
        assert!(reports.iter().all(|r| !r.ranked.is_empty()));
    }

    #[test]
    fn group_aliases_without_merging_versions() {
        assert_eq!(
            normalize("GPT-6.3-Astra"),
            normalize("GPT-6.3 Astra · INWO")
        );
        assert_ne!(normalize("GPT-6.3-Astra"), normalize("GPT-6.2 Astra"));
        assert_ne!(normalize("GPT-6.3"), normalize("GPT-63"));
    }

    #[test]
    fn compare_only_valid_distributions() {
        let report = |digits| Report {
            status: String::new(),
            ranked: vec![],
            digits,
        };
        let a = report(Some([0.1; 10]));
        let mut b = [0.1; 10];
        b[0] = 0.2;
        b[1] = 0.;
        assert_eq!(a.distance(&a), Some(0.));
        assert_eq!(a.distance(&report(Some(b))), Some(0.1));
        assert_eq!(a.distance(&report(None)), None);
    }
}
