//! A reading session belongs to the window, so changing books keeps it going.

use std::time::{Duration, Instant};

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        switch::Switch,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, card, chip, icon, icon_button, modal, primary};

use super::model::{AppModel, act};
use crate::action::Action;

const PRESETS: [u64; 3] = [15, 25, 45];
const MAX_MINUTES: u64 = 180;
const EXTRA_MINUTES: u64 = 5;
const FINAL_MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Countdown {
    Idle,
    Running(Instant),
    Paused(Duration),
    Finished,
}

impl Countdown {
    fn start(minutes: u64, now: Instant) -> Self {
        Self::Running(now + Duration::from_secs(minutes * 60))
    }

    fn toggle(self, now: Instant) -> Self {
        match self {
            Self::Running(deadline) if deadline > now => Self::Paused(deadline - now),
            Self::Running(_) => Self::Finished,
            Self::Paused(left) => Self::Running(now + left),
            other => other,
        }
    }

    // Work from the deadline so backgrounding the window or sleeping does not
    // turn delayed callbacks into extra minutes of reading time.
    fn tick(&mut self, now: Instant) -> Option<Duration> {
        let Self::Running(deadline) = *self else { return None };
        let left = deadline.saturating_duration_since(now);
        if left.is_zero() {
            *self = Self::Finished;
            return None;
        }
        let fraction = Duration::from_nanos(u64::from(left.subsec_nanos()));
        Some(if fraction.is_zero() { Duration::from_secs(1) } else { fraction })
    }

    fn remaining(self, now: Instant) -> Option<Duration> {
        match self {
            Self::Running(deadline) => Some(deadline.saturating_duration_since(now)),
            Self::Paused(left) => Some(left),
            Self::Finished => Some(Duration::ZERO),
            Self::Idle => None,
        }
    }

    fn display(self, now: Instant) -> Option<String> {
        let left = self.remaining(now)?;
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        Some(format!("{:02}:{:02}", seconds / 60, seconds % 60))
    }
}

pub struct ReadingTimer {
    model: Entity<AppModel>,
    countdown: Countdown,
    duration: Duration,
    ticker: Option<Task<()>>,
    minutes: Entity<InputState>,
    focus: FocusHandle,
    open: bool,
    invalid_minutes: bool,
    before: Option<FocusHandle>,
    _input: Subscription,
}

impl ReadingTimer {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let minutes = cx.new(|cx| InputState::new(window, cx).placeholder("Minutes"));
        let input = cx.subscribe_in(&minutes, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.start_custom(window, cx),
            InputEvent::Change if this.invalid_minutes => {
                this.invalid_minutes = false;
                cx.notify();
            }
            _ => {}
        });
        Self {
            model,
            countdown: Countdown::Idle,
            duration: Duration::ZERO,
            ticker: None,
            minutes,
            focus: cx.focus_handle(),
            open: false,
            invalid_minutes: false,
            before: None,
            _input: input,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.before = window.focused(cx);
        self.open = true;
        if self.countdown == Countdown::Idle {
            self.minutes.update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.invalid_minutes = false;
        if let Some(focus) = self.before.take() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn start(&mut self, minutes: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.countdown = Countdown::start(minutes, Instant::now());
        self.duration = Duration::from_secs(minutes * 60);
        self.close(window, cx);
        self.watch(cx);
    }

    fn start_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.minutes.read(cx).value();
        if let Some(minutes) = value.trim().parse::<u64>().ok().filter(|n| (1..=MAX_MINUTES).contains(n)) {
            self.start(minutes, window, cx);
        } else {
            self.invalid_minutes = true;
            cx.notify();
        }
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.countdown = Countdown::Idle;
        self.ticker = None;
        self.close(window, cx);
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        self.ticker = match self.tick(cx) {
            Some(mut delay) => Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(delay).await;
                    let Ok(Some(next)) = this.update(cx, |this, cx| {
                        let next = this.tick(cx);
                        cx.notify();
                        next
                    }) else {
                        break;
                    };
                    delay = next;
                }
            })),
            None => None,
        };
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let mut countdown = self.countdown;
        let next = countdown.tick(Instant::now());
        self.set_countdown(countdown, cx);
        next
    }

    fn set_countdown(&mut self, countdown: Countdown, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.countdown, countdown);
        if before != Countdown::Finished && countdown == Countdown::Finished {
            act(&self.model, Action::ReadingTimerFinished, cx);
        }
    }

    pub fn launcher(timer: &Entity<Self>, cx: &App) -> Button {
        let timer = timer.clone();
        icon_button("reading-timer", "clock", "Reading timer")
            .text_color(cx.palette().accent)
            .on_click(move |_, window, cx| timer.update(cx, |timer, cx| timer.open(window, cx)))
    }

    pub fn floating(timer: &Entity<Self>, animate: bool, at_bottom: bool, cx: &App) -> Option<Div> {
        let state = timer.read(cx);
        let (countdown, duration) = (state.countdown, state.duration);
        let now = Instant::now();
        let time = countdown.display(now)?;
        let p = cx.palette();
        let running = matches!(countdown, Countdown::Running(_));
        let urgent = running && countdown.remaining(now).is_some_and(|left| left <= FINAL_MINUTE);
        let (status, color, label) = match countdown {
            Countdown::Finished => ("Time's up", p.accent, "Reading session complete".into()),
            Countdown::Paused(_) => ("Paused", p.muted, format!("Reading timer paused, {time} remaining")),
            _ if urgent => ("Last minute", p.danger, format!("Reading timer, last minute, {time} remaining")),
            _ => ("Time left", p.accent, format!("Reading timer, {time} remaining")),
        };
        let face = move |now: Instant| {
            let remaining = countdown.remaining(now).unwrap_or_default();
            let elapsed = duration.saturating_sub(remaining).as_secs_f32();
            let progress = (remaining.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
            let hand = if animate { (elapsed / 8.0).fract() } else { 0.13 };
            let halo =
                if urgent && animate { 0.12 + 0.10 * (elapsed * std::f32::consts::PI).sin().powi(2) } else { 0.12 };
            clock_face(color, progress, hand, halo)
        };
        let clock = if countdown == Countdown::Finished {
            div()
                .size(px(44.0))
                .rounded_full()
                .bg(color.opacity(0.12))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("check").size(px(22.0)).text_color(color))
                .into_any_element()
        } else if running && animate {
            div()
                .size(px(44.0))
                .with_animation(
                    "floating-reading-clock-sweep",
                    Animation::new(Duration::from_secs(8)).repeat().with_max_fps(24.0),
                    move |el, _| el.child(face(Instant::now())),
                )
                .into_any_element()
        } else {
            face(now).into_any_element()
        };
        let timer = timer.clone();
        let clock = Button::new("floating-reading-clock")
            .ghost()
            .h(px(60.0))
            .px(px(10.0))
            .accessibility_label(label)
            .tooltip("Reading timer controls")
            .child(
                div().flex().items_center().gap_2().child(clock).child(
                    div()
                        .min_w(px(76.0))
                        .flex()
                        .flex_col()
                        .items_start()
                        .child(
                            div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(time),
                        )
                        .child(div().text_size(p.small()).text_color(p.muted).child(status)),
                ),
            )
            .on_click(move |_, window, cx| timer.update(cx, |timer, cx| timer.open(window, cx)));
        Some(
            card(cx)
                .absolute()
                .right_4()
                .shadow_lg()
                .occlude()
                .border_color(color.opacity(if urgent { 0.65 } else { 0.25 }))
                .map(|el| if at_bottom { el.bottom_4() } else { el.top_3() })
                .child(clock),
        )
    }

    fn setup(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().flex_wrap().gap_2().children(PRESETS.map(|minutes| {
                let button = chip(("reading-minutes", minutes as usize), format!("{minutes} min"));
                let button = if minutes == 25 { button.primary() } else { button };
                button.on_click(cx.listener(move |this, _, window, cx| this.start(minutes, window, cx)))
            })))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(p.small()).child("Custom duration"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().child(Input::new(&self.minutes).aria_label("Reading minutes")),
                            )
                            .child(primary("start-reading-timer", "Start").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.start_custom(window, cx);
                                },
                            ))),
                    )
                    .when(self.invalid_minutes, |el| {
                        el.child(
                            div()
                                .id("reading-minutes-error")
                                .role(Role::Status)
                                .text_size(p.small())
                                .text_color(p.danger)
                                .child(format!("Enter a whole number from 1 to {MAX_MINUTES}.")),
                        )
                    }),
            )
    }

    fn controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let paused = matches!(self.countdown, Countdown::Paused(_));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(34.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child(self.countdown.display(Instant::now()).unwrap_or_default()),
            )
            .child(div().text_size(p.small()).text_color(p.muted).child(if paused {
                "Paused"
            } else {
                "Time remaining"
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .mt_2()
                    .child(primary("pause-reading-timer", if paused { "Resume" } else { "Pause" }).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.set_countdown(this.countdown.toggle(Instant::now()), cx);
                            this.watch(cx);
                        }),
                    ))
                    .child(
                        chip("end-reading-session", "End session")
                            .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))),
                    ),
            )
    }

    fn complete(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        div()
            .id("reading-session-complete")
            .test_support()
            .role(Role::Status)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("circle-check").size(px(18.0)).text_color(p.accent))
                    .child("Reading session complete"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(chip("extend-reading-timer", "Add 5 min").primary().on_click(cx.listener(
                        |this, _, window, cx| {
                            this.start(EXTRA_MINUTES, window, cx);
                        },
                    )))
                    .child(
                        chip("dismiss-reading-timer", "Dismiss")
                            .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))),
                    ),
            )
    }
}

impl Render for ReadingTimer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.open {
            let timer = cx.entity();
            let body = match self.countdown {
                Countdown::Idle => self.setup(cx).into_any_element(),
                Countdown::Finished => self.complete(cx).into_any_element(),
                _ => self.controls(cx).into_any_element(),
            };
            let panel = div()
                .id("reading-timer-panel")
                .track_focus(&self.focus)
                .tab_group()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Reading timer")
                        .child(
                            icon_button("close-reading-timer", "x", "Close reading timer")
                                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                        ),
                )
                .child(body)
                .child(
                    div().border_t_1().border_color(cx.palette().border).pt_3().child(
                        Switch::new("reading-timer-sound")
                            .checked(self.model.read(cx).state.settings.reading_timer_sound)
                            .label("Sound when finished")
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                act(&this.model, Action::SetReadingTimerSound(*on), cx);
                                cx.notify();
                            })),
                    ),
                );
            return modal(
                "reading-timer-dialog",
                size(px(350.0), px(0.0)),
                panel,
                move |window, cx| {
                    timer.update(cx, |timer, cx| timer.close(window, cx));
                },
                cx,
            )
            .into_any_element();
        }
        if self.countdown == Countdown::Finished {
            return div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(68.0))
                .px_4()
                .flex()
                .justify_center()
                .child(card(cx).occlude().shadow_lg().p_3().child(self.complete(cx)))
                .into_any_element();
        }
        div().size_0().into_any_element()
    }
}

fn clock_face(color: Hsla, progress: f32, phase: f32, halo: f32) -> impl IntoElement {
    div().relative().size(px(44.0)).flex_none().rounded_full().bg(color.opacity(halo)).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let center = bounds.center();
                let at = |turn: f32, radius: f32| {
                    let angle = turn * std::f32::consts::TAU;
                    center + point(px(angle.sin() * radius), px(-angle.cos() * radius))
                };
                for (turn, ink) in [(1.0, color.opacity(0.22)), (progress, color)] {
                    if turn <= 0.0 {
                        continue;
                    }
                    let radius = 17.0;
                    let radii = point(px(radius), px(radius));
                    let mut ring = PathBuilder::stroke(px(2.0));
                    ring.move_to(at(0.0, radius));
                    if turn > 0.5 {
                        ring.arc_to(radii, px(0.0), false, true, at(0.5, radius));
                    }
                    ring.arc_to(radii, px(0.0), false, true, at(turn, radius));
                    if let Ok(path) = ring.build() {
                        window.paint_path(path, ink);
                    }
                }
                let mut hands = PathBuilder::stroke(px(1.65));
                hands.move_to(at(0.82, 6.0));
                hands.line_to(center);
                hands.line_to(at(phase, 10.5));
                if let Ok(path) = hands.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .absolute()
        .inset_0(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pausing_preserves_partial_seconds_until_resume() {
        let start = Instant::now();
        let paused = Countdown::start(1, start).toggle(start + Duration::from_millis(1_200));
        assert_eq!(paused.display(start + Duration::from_secs(80)).as_deref(), Some("00:59"));
        let resume = start + Duration::from_secs(80);
        let mut timer = paused.toggle(resume);
        assert_eq!(timer.tick(resume), Some(Duration::from_millis(800)));
        assert_eq!(timer.display(resume + Duration::from_millis(800)).as_deref(), Some("00:58"));
        assert_eq!(timer.tick(resume + Duration::from_millis(58_800)), None);
        assert_eq!(timer, Countdown::Finished);
    }

    #[test]
    fn a_delayed_tick_finishes_at_the_original_deadline() {
        let start = Instant::now();
        let mut timer = Countdown::start(15, start);
        let later = start + Duration::from_secs(16 * 60);
        assert_eq!(timer.toggle(later), Countdown::Finished);
        assert_eq!(timer.tick(later), None);
        assert_eq!(timer, Countdown::Finished);
        assert_eq!(Countdown::start(EXTRA_MINUTES, later).display(later).as_deref(), Some("05:00"));
    }
}
