//! Main borderless, always-on-top window view.

use std::path::PathBuf;
use std::time::{Duration, Instant};

#[cfg(feature = "gpui-component-ui")]
use gpui::AppContext as _;
use gpui::{
    Bounds, Context, FontWeight, IntoElement, ParentElement, Render, Styled, Subscription, Task,
    Window, div, point, px,
};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use tips_core::i18n::{I18n, Locale};
use tips_core::snap::{Rect, snap_rect};

use crate::hotkey::HotkeyRegistration;
use crate::platform;
use crate::report::{HotkeyEvent as ReportHotkeyEvent, Report, SnapEvent, now_ms};
use crate::tray::{MENU_QUIT_ID, MENU_SHOW_ID, TrayHandle};

#[cfg(feature = "gpui-component-ui")]
use gpui_component::{
    ActiveTheme as _,
    input::{Textarea, TextareaState},
    text::TextView,
};

pub struct AppView {
    i18n: I18n,
    report: Report,
    report_path: Option<PathBuf>,
    _hotkey: Option<HotkeyRegistration>,
    hotkey_count: u32,
    _tray: Option<TrayHandle>,
    snap_threshold: f64,
    peer_bounds: Option<Rect>,
    requested_origin: (f64, f64),
    last_size: Option<(f64, f64)>,
    last_snap_target: Option<(f64, f64)>,
    last_snap_at: Option<Instant>,
    snap_armed_at: Instant,
    snapping: bool,
    chrome_retries: u8,
    #[cfg(feature = "gpui-component-ui")]
    textarea: gpui::Entity<TextareaState>,
    sample_body: String,
    sample_title: String,
    _subscriptions: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl AppView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        i18n: I18n,
        mut report: Report,
        report_path: Option<PathBuf>,
        hotkey: Option<HotkeyRegistration>,
        tray: Option<TrayHandle>,
        peer_bounds: Option<Rect>,
        snap_threshold: f64,
        requested_origin: (f64, f64),
        keep_tasks: Vec<Task<()>>,
    ) -> Self {
        // Apply borderless + always-on-top chrome through raw-window-handle.
        match platform::apply_borderless_and_topmost(window) {
            Ok(info) => {
                report.window.platform = info.platform.to_string();
                report.window.raw_handle = info.raw_handle.clone();
                report.window.borderless_requested = true;
                report.window.borderless_applied = info.borderless_applied;
                report.window.always_on_top_requested = true;
                report.window.always_on_top_applied = info.always_on_top_applied;
                log::info!(
                    "window chrome applied: platform={} handle={:?} borderless={} topmost={}",
                    info.platform,
                    info.raw_handle,
                    info.borderless_applied,
                    info.always_on_top_applied
                );
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("window chrome failed: {message}");
                report.window.chrome_error = Some(message.clone());
                report.errors.push(format!("window chrome: {message}"));
            }
        }
        let bounds = window.bounds();
        report.window.initial_bounds = Some([
            bounds.origin.x.as_f32() as f64,
            bounds.origin.y.as_f32() as f64,
            bounds.size.width.as_f32() as f64,
            bounds.size.height.as_f32() as f64,
        ]);
        report.snap.threshold_px = snap_threshold;
        report.snap.peer_bounds = peer_bounds.map(|r| [r.x, r.y, r.w, r.h]);
        report.write(report_path.as_deref());
        log::info!(
            "main window opened: bounds={:?} report={:?}",
            bounds,
            report_path
        );

        let sample_title = i18n.t("note.sample.title");
        let sample_body = i18n.t("note.sample.body");

        #[cfg(feature = "gpui-component-ui")]
        let textarea = {
            let placeholder = i18n.t("notes.placeholder");
            let initial_value = i18n.t("notes.sample.input");
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(initial_value)
                    .auto_grow(2, 2)
            })
        };

        let bounds_subscription =
            cx.observe_window_bounds(window, Self::on_bounds_changed);

        // Retry EWMH state after the window is mapped; some X11 WMs only apply
        // _NET_WM_STATE_ABOVE once the window exists on screen.
        let chrome_task = cx.spawn_in(window, async move |this, cx| {
            for delay_ms in [250u64, 500u64, 750u64] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let res = this.update_in(cx, |view, window, cx| {
                    // Some WMs (xfwm4's default placement) ignore the initial
                    // position request, so place the window explicitly once
                    // it is mapped, then re-assert EWMH state.
                    let current = window.bounds();
                    let target = Bounds::new(
                        point(px(view.requested_origin.0 as f32), px(view.requested_origin.1 as f32)),
                        current.size,
                    );
                    if let Err(err) = platform::move_window(window, target) {
                        log::error!("initial placement failed: {err:#}");
                    }
                    view.reapply_chrome(window, cx);
                });
                if res.is_err() {
                    return;
                }
            }
        });

        // Poll the global-hotkey and tray event channels on the GPUI main
        // thread. The background timer keeps this cheap without blocking.
        let poll_task = cx.spawn_in(window, async move |this, cx| {
            let mut ticker = 0u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                ticker += 1;
                let res = this.update_in(cx, |view, window, cx| {
                    let mut changed = false;
                    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                        if event.state() == HotKeyState::Pressed {
                            view.hotkey_count += 1;
                            view.report.hotkey_events.push(ReportHotkeyEvent {
                                timestamp_ms: now_ms(),
                                id: event.id(),
                                state: "pressed".to_string(),
                                count: view.hotkey_count,
                            });
                            log::info!(
                                "global hotkey pressed (count={})",
                                view.hotkey_count
                            );
                            window.activate_window();
                            changed = true;
                        }
                    }
                    while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                        if event.id == MENU_QUIT_ID {
                            log::info!("tray menu: quit");
                            cx.quit();
                        } else if event.id == MENU_SHOW_ID {
                            log::info!("tray menu: show");
                            window.activate_window();
                        }
                    }
                    while tray_icon::TrayIconEvent::receiver().try_recv().is_ok() {
                        view.report.tray_events += 1;
                        changed = true;
                    }
                    // Periodically refresh the window bounds snapshot in the
                    // report so external verifiers can read where the app is.
                    if ticker.is_multiple_of(10) {
                        update_bounds_snapshot(view, window);
                        changed = true;
                    }
                    if changed {
                        update_bounds_snapshot(view, window);
                        view.report.write(view.report_path.as_deref());
                        cx.notify();
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        });

        let mut tasks = keep_tasks;
        tasks.push(chrome_task);
        tasks.push(poll_task);

        Self {
            i18n,
            report,
            report_path,
            _hotkey: hotkey,
            hotkey_count: 0,
            _tray: tray,
            snap_threshold,
            peer_bounds,
            requested_origin,
            last_size: None,
            last_snap_target: None,
            last_snap_at: None,
            snap_armed_at: Instant::now() + Duration::from_millis(1200),
            snapping: false,
            chrome_retries: 0,
            #[cfg(feature = "gpui-component-ui")]
            textarea,
            sample_body,
            sample_title,
            _subscriptions: vec![bounds_subscription],
            _tasks: tasks,
        }
    }

    fn reapply_chrome(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.chrome_retries += 1;
        match platform::apply_borderless_and_topmost(window) {
            Ok(info) => {
                self.report.window.platform = info.platform.to_string();
                self.report.window.raw_handle = info.raw_handle;
                self.report.window.borderless_applied = info.borderless_applied;
                self.report.window.always_on_top_applied = info.always_on_top_applied;
                self.report.window.chrome_error = None;
            }
            Err(err) => {
                let message = format!("{err:#}");
                self.report.window.chrome_error = Some(message.clone());
                self.report.errors.push(format!("chrome retry: {message}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn on_bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        update_bounds_snapshot(self, window);
        if self.snapping || Instant::now() < self.snap_armed_at {
            return;
        }
        if let Some(at) = self.last_snap_at
            && at.elapsed() < Duration::from_millis(180)
        {
            return;
        }
        let bounds = window.bounds();
        let logical = Rect::new(
            bounds.origin.x.as_f32() as f64,
            bounds.origin.y.as_f32() as f64,
            bounds.size.width.as_f32() as f64,
            bounds.size.height.as_f32() as f64,
        );
        // Skip the first observation and pure resizes: only moves snap.
        if let Some((w, h)) = self.last_size {
            if (w - logical.w).abs() > 0.5 || (h - logical.h).abs() > 0.5 {
                self.last_size = Some((logical.w, logical.h));
                return;
            }
        } else {
            self.last_size = Some((logical.w, logical.h));
            return;
        }
        if let Some((x, y)) = self.last_snap_target
            && (x - logical.x).abs() < 1.5
            && (y - logical.y).abs() < 1.5
        {
            return;
        }

        let Some(display) = window.display(cx) else {
            return;
        };
        let display_bounds = display.bounds();
        let screen = Rect::new(
            display_bounds.origin.x.as_f32() as f64,
            display_bounds.origin.y.as_f32() as f64,
            display_bounds.size.width.as_f32() as f64,
            display_bounds.size.height.as_f32() as f64,
        );
        self.report.snap.screen_bounds = Some([screen.x, screen.y, screen.w, screen.h]);
        let others: Vec<Rect> = self.peer_bounds.into_iter().collect();
        let result = snap_rect(logical, screen, &others, self.snap_threshold);
        if !result.snapped(logical) {
            return;
        }

        let target = Bounds::new(
            point(px(result.rect.x as f32), px(result.rect.y as f32)),
            bounds.size,
        );
        self.snapping = true;
        match platform::move_window(window, target) {
            Ok(()) => {
                log::info!(
                    "snap: {:?} -> {:?} hits={:?}",
                    logical,
                    result.rect,
                    result.hits
                );
                self.last_snap_target = Some((result.rect.x, result.rect.y));
                self.last_snap_at = Some(Instant::now());
                self.report.snap.events.push(SnapEvent {
                    timestamp_ms: now_ms(),
                    from: [logical.x, logical.y, logical.w, logical.h],
                    to: [result.rect.x, result.rect.y, result.rect.w, result.rect.h],
                    hits: result.hits,
                });
                self.report.write(self.report_path.as_deref());
                cx.notify();
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("snap move failed: {message}");
                self.report.errors.push(format!("snap move: {message}"));
                self.report.write(self.report_path.as_deref());
            }
        }
        self.snapping = false;
    }

    fn status_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let window_line = self.i18n.t("status.window");
        let chrome_suffix = match &self.report.window.chrome_error {
            Some(err) => format!(" [{}]", self.i18n.tf("common.failed", &[("error", err)])),
            None => String::new(),
        };
        lines.push(format!("• {window_line}{chrome_suffix}"));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.snap",
                &[("threshold", &format!("{:.0}", self.snap_threshold))]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n
                .tf("status.hotkey", &[("hotkey", crate::hotkey::DEFAULT_BINDING)])
        ));
        let tray_status = if self.report.tray.initialized {
            self.i18n.t("common.enabled")
        } else {
            let error = self
                .report
                .tray
                .error
                .as_deref()
                .unwrap_or("unknown error");
            self.i18n.tf("common.failed", &[("error", &truncate(error, 140))])
        };
        lines.push(format!(
            "• {}",
            self.i18n.tf("status.tray", &[("status", &tray_status)])
        ));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.db",
                &[
                    ("version", &self.report.db.schema_version.to_string()),
                    ("journal", &self.report.db.journal_mode),
                ]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.i18n",
                &[
                    ("locale", self.i18n.locale().code()),
                    ("label", self.i18n.locale().label()),
                ]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n
                .tf("status.ui", &[("backend", &self.report.ui_backend)])
        ));
        if self.hotkey_count > 0 {
            lines.push(format!(
                "• {}",
                self.i18n.tf(
                    "status.hotkey.triggered",
                    &[("count", &self.hotkey_count.to_string())]
                )
            ));
        }
        if self.report.tray_events > 0 {
            lines.push(format!("• tray events: {}", self.report.tray_events));
        }
        lines
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_component(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (background, foreground, muted_foreground, border, primary) = {
            let theme = cx.theme();
            (
                theme.background,
                theme.foreground,
                theme.muted_foreground,
                theme.border,
                theme.primary,
            )
        };
        let lines = self.status_lines();
        let markdown = format!("# {}\n\n{}", self.sample_title, self.sample_body);
        let preview_label = self.i18n.t("notes.preview");

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(background)
            .text_color(foreground)
            .border_1()
            .border_color(primary)
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(self.i18n.t("app.title")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted_foreground)
                    .child(self.i18n.t("app.subtitle")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .text_sm()
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.i18n.t("notes.heading")),
            )
            .child(Textarea::new(&self.textarea).w_full().h(px(58.)))
            .child(
                div()
                    .text_xs()
                    .text_color(muted_foreground)
                    .child(preview_label),
            )
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(TextView::markdown("m0-markdown-preview", markdown).selectable(true)),
            )
    }

    #[cfg(not(feature = "gpui-component-ui"))]
    fn render_fallback(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lines = self.status_lines();
        let markdown_plain = format!("# {}\n\n{}", self.sample_title, self.sample_body);
        let preview_label = self.i18n.t("notes.preview");
        let background = gpui::rgb(0x111827);
        let foreground = gpui::rgb(0xf9fafb);
        let muted = gpui::rgb(0x9ca3af);
        let border = gpui::rgb(0x374151);
        let primary = gpui::rgb(0x3b82f6);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(background)
            .text_color(foreground)
            .border_1()
            .border_color(primary)
            .font_family(if cfg!(target_os = "linux") {
                "Noto Sans CJK SC"
            } else {
                ".SystemUIFont"
            })
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(self.i18n.t("app.title")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(self.i18n.t("app.subtitle")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .text_sm()
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.i18n.t("notes.heading")),
            )
            .child(
                div()
                    .w_full()
                    .h(px(58.))
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .text_sm()
                    .text_color(muted)
                    .child(self.i18n.t("notes.placeholder")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(preview_label),
            )
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_sm()
                    .child(markdown_plain),
            )
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "gpui-component-ui")]
        {
            self.render_component(window, cx).into_any_element()
        }
        #[cfg(not(feature = "gpui-component-ui"))]
        {
            self.render_fallback(window, cx).into_any_element()
        }
    }
}

fn update_bounds_snapshot(view: &mut AppView, window: &Window) {
    let bounds = window.bounds();
    view.report.window.initial_bounds = Some([
        bounds.origin.x.as_f32() as f64,
        bounds.origin.y.as_f32() as f64,
        bounds.size.width.as_f32() as f64,
        bounds.size.height.as_f32() as f64,
    ]);
}

fn truncate(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_string()
    } else {
        let mut out: String = input.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Snapshot of the current i18n state for the report.
pub fn i18n_report(i18n: &I18n) -> crate::report::I18nReport {
    let locale: Locale = i18n.locale();
    crate::report::I18nReport {
        locale: locale.code().to_string(),
        label: locale.label().to_string(),
        title: i18n.t("app.title"),
        subtitle: i18n.t("app.subtitle"),
        missing_keys: i18n.missing_keys(locale),
    }
}
