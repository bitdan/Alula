//! 总览中的分组、额度和任务摘要。
use super::*;
use crate::app::agent::overview::schedule::Action;
use alula_host::schedule::Task;

impl Pen<'_, '_> {
    pub(super) fn group(&mut self, rows: usize, extra: f32) {
        self.card(
            Rect::new(self.x, self.y, self.w, ROW * rows as f32 + extra),
            false,
        );
    }

    fn divider(&mut self, y: f32) {
        let line = Rect::new(self.x + INSET, y, (self.w - 2. * INSET).max(0.), 1.);
        self.frame
            .rect_clipped(line, 0., self.app.palette.border, self.clip);
    }

    pub(super) fn group_row(&mut self, rect: Rect) {
        if self.over(rect) {
            self.frame
                .rect_clipped(rect, RADIUS_ROW + 2., self.app.palette.hover, self.clip);
        }
        self.divider(rect.bottom());
    }

    fn links(&mut self, row: Rect, links: &[(&str, OverviewHit)], reserve: f32) -> f32 {
        let p = std::sync::Arc::clone(&self.app.palette);
        let mut right = row.right();
        for (label, hit) in links {
            let w = self.frame.measure(self.small(), label).ceil() + 16.;
            if right - w < row.x + reserve {
                break;
            }
            let button = Rect::new(right - w, row.y + (row.h - BUTTON) / 2., w, BUTTON);
            if self.over(button) {
                self.frame
                    .rect_clipped(button, RADIUS_ROW, p.hover, self.clip);
            }
            self.text((button.x + 8., w - 14.), button, label, p.accent);
            self.hit(button, hit.clone());
            right -= w;
        }
        right
    }

    pub(super) fn overview_links(&mut self, links: &[(&str, OverviewHit)]) {
        let row = Rect::new(self.x, self.y - HEAD, self.w, HEAD);
        self.links(row, links, 100.);
    }

    pub(super) fn usage(&mut self, panel: &OverviewPanel) {
        let p = std::sync::Arc::clone(&self.app.palette);
        self.head(t!("agent-overview-quota"), "", p.text);
        let loading = panel.reading_quota.is_some();
        if !loading {
            self.overview_links(&[(
                t!("agent-overview-quota-refresh"),
                OverviewHit::RefreshQuota,
            )]);
        }
        let quotas = quota::left(saved_now());
        let rows = Backend::ALL.map(|backend| {
            let windows = quotas
                .iter()
                .find(|q| q.agent == backend.key())
                .map_or(&[][..], |q| q.windows.as_slice());
            let status = match backend {
                Backend::Codex if loading => t!("agent-pull-panel-refreshing"),
                Backend::Codex if panel.quota_failed && !windows.is_empty() => {
                    t!("agent-overview-quota-cached")
                }
                Backend::Codex if panel.quota_failed => t!("agent-overview-quota-failed"),
                Backend::Claude if windows.is_empty() => t!("agent-overview-quota-claude"),
                _ if windows.is_empty() => t!("agent-overview-quota-none"),
                _ => "",
            };
            let stacked = self.w < 410.;
            let extra = if windows.is_empty() {
                0.
            } else {
                LINE * (windows.len() - 1 + usize::from(stacked) + usize::from(!status.is_empty()))
                    as f32
            };
            (backend, windows, status, extra)
        });
        self.group(rows.len(), rows.iter().map(|r| r.3).sum());
        for (i, (backend, windows, status, extra)) in rows.into_iter().enumerate() {
            if i > 0 {
                self.divider(self.y);
            }
            let (left, right) = (self.x + INSET, self.x + self.w - INSET);
            let y = self.y + if windows.is_empty() { 15. } else { 6. };
            let row = Rect::new(left, y, right - left, 20.);
            icons::agent(
                self.frame,
                backend,
                (left + 9., y + 10.),
                17.,
                p.text,
                self.clip,
            );
            let x = left + 26.;
            let name_w = self.text((x, right - x), row, backend.name(), p.text);
            let mut from = x + name_w + 8.;
            let mut line = row;
            if self.w < 410. && !windows.is_empty() {
                line.y += LINE;
                from = left;
            }
            for (n, window) in windows.iter().enumerate() {
                let ink = match window.left {
                    0..=10 => p.error,
                    11..=25 => p.warning,
                    _ => p.text_muted,
                };
                let label = window_text(window);
                let start = (right - self.frame.measure(self.small(), &label).ceil()).max(from);
                self.text((start, right - start + 1.), line, &label, ink);
                if n == 0 {
                    let track = Rect::new(left, line.bottom() + 5., (right - left).max(0.), 5.);
                    self.frame.rect_clipped(track, 2.5, p.border, self.clip);
                    let fill = Rect::new(
                        left,
                        track.y,
                        track.w * f32::from(window.left) / 100.,
                        track.h,
                    );
                    self.frame.rect_clipped(
                        fill,
                        2.5,
                        if window.left <= 25 { ink } else { p.accent },
                        self.clip,
                    );
                    line.y += 12.;
                }
                line.y += LINE;
                from = left;
            }
            if !status.is_empty() {
                let start = (right - self.frame.measure(self.small(), status).ceil()).max(from);
                self.text((start, right - start + 1.), line, status, p.text_muted);
            }
            self.y += ROW + extra;
        }
    }

    pub(super) fn schedule_summary(
        &mut self,
        task: &Task,
        when: &str,
        buttons: Vec<(&str, Action)>,
    ) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let rect = Rect::new(self.x, self.y, self.w, ROW);
        self.card(rect, false);
        let actions: Vec<_> = buttons
            .into_iter()
            .map(|(label, a)| (label, OverviewHit::Schedule(a)))
            .collect();
        let right = self.links(rect.inset(4., 0.), &actions, 170.);
        let title = Rect::new(rect.x, rect.y, right - rect.x, ROW);
        if self.over(title) {
            self.frame
                .rect_clipped(title, RADIUS_ROW, p.hover, self.clip);
        }
        self.hit(title, OverviewHit::Schedule(Action::Task(task.id)));
        icons::agent(
            self.frame,
            task.plan.backend,
            (rect.x + INSET + 9., rect.y + ROW / 2.),
            18.,
            p.text,
            self.clip,
        );
        let left = rect.x + INSET + 28.;
        let mut line = Rect::new(left, rect.y + 5., right - left - 6., 20.);
        self.text((left, line.w), line, &task.plan.title(), p.text);
        line.y += 20.;
        let project = winc_editor::git::repo_name(&task.plan.project);
        self.text(
            (left, line.w),
            line,
            &format!("{project} · {when}"),
            p.text_muted,
        );
        self.y += ROW + 6.;
    }
}
