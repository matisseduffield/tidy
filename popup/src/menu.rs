//! What a click on the icon with the other button shows: a small list. Settings and Quit are always there, and only what someone may need
//! in a hurry comes before them. A new version is at the top while there is one.
//! The same file in every app.

use crate::{
    look::{BLUE, QUIET, TEXT, medium, white},
    motion, notice, paint,
};
use eframe::egui::{self, Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use renew::Updates;

const WIDE: f32 = 184.0;
const ROW: f32 = 32.0;
/// Around the rows.
const EDGE: f32 = 6.0;
/// The line above Quit, with the room around it.
const BREAK: f32 = 11.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Choice {
    Lock,
    Pause,
    Resume,
    Settings,
    Quit,
}

impl Choice {
    fn says(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Settings => "Settings",
            Self::Quit => "Quit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// The new version is on its way. Its page comes next.
    Update,
    Of(Choice),
}

/// How big the sheet is, without the room for its shadow.
pub fn size(choices: &[Choice], updates: &Updates) -> Vec2 {
    let rows = choices.len() + usize::from(notice::offer(updates).is_some());
    vec2(WIDE, 2.0 * EDGE + rows as f32 * ROW + BREAK)
}

/// The part of the window for a sheet this wide, its shadow's room with it. It's in the middle, as the window is over the icon: a page of
/// another width then stays where it is, also in the one picture before the window has its size.
pub fn across(ctx: &egui::Context, wide: f32) -> f32 {
    motion::near(ctx, ((ctx.content_rect().width() - wide) / 2.0).max(0.0))
}

/// Quit is the last of the choices.
pub fn draw(ui: &egui::Ui, sheet: Rect, choices: &[Choice], updates: &Updates) -> Option<Pressed> {
    let (mut pressed, mut top) = (None, sheet.top() + EDGE);
    let mut next = |high: f32| {
        top += high;
        Rect::from_min_size(pos2(sheet.left() + EDGE, top - high), vec2(sheet.width() - 2.0 * EDGE, high))
    };
    if let Some(words) = notice::offer(updates)
        && row(ui, next(ROW), None, &words)
    {
        updates.get();
        pressed = Some(Pressed::Update);
    }
    for choice in choices {
        if *choice == Choice::Quit {
            let (gap, dot) = (next(BREAK), 1.0 / ui.ctx().pixels_per_point());
            let y = motion::near(ui.ctx(), gap.center().y - dot / 2.0) + dot / 2.0;
            ui.painter().hline(gap.shrink2(vec2(10.0, 0.0)).x_range(), y, Stroke::new(dot, white(20)));
        }
        if row(ui, next(ROW), Some(*choice), choice.says()) {
            pressed = Some(Pressed::Of(*choice));
        }
    }
    pressed
}

/// A new version's has no choice, and a blue dot at its end, as the icon has one.
fn row(ui: &egui::Ui, rect: Rect, choice: Option<Choice>, words: &str) -> bool {
    let answer = ui.interact(rect, Id::unique(("menu", choice)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let lit = motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK);
    if lit > 0.0 {
        // It grows from the middle.
        painter.rect_filled(Rect::from_center_size(rect.center(), rect.size() * vec2(0.9 + 0.1 * lit, 0.8 + 0.2 * lit)), CornerRadius::same(8), white(20).gamma_multiply(lit));
    }
    if answer.has_focus() {
        painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    sign(painter, rect.left_center() + vec2(18.0, 0.0), choice, QUIET.lerp_to_gamma(TEXT, lit));
    let galley = painter.layout_no_wrap(words.to_owned(), medium(13.0), TEXT);
    painter.galley(pos2(rect.left() + 36.0, motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, TEXT);
    if choice.is_none() {
        painter.circle_filled(rect.right_center() - vec2(14.0, 0.0), 3.5, BLUE);
    }
    answer.clicked()
}

fn sign(painter: &Painter, at: Pos2, choice: Option<Choice>, ink: Color32) {
    let line = |points: &[(f32, f32)], closed: bool| paint::line(painter, &points.iter().map(|(x, y)| at + vec2(*x, *y)).collect::<Vec<_>>(), closed, 1.5, ink);
    let Some(choice) = choice else {
        for points in [&[(0.0, -5.4), (0.0, 2.0)][..], &[(-3.1, -1.1), (0.0, 2.0), (3.1, -1.1)], &[(-4.8, 5.2), (4.8, 5.2)]] {
            line(points, false);
        }
        return;
    };
    match choice {
        Choice::Settings => {
            for (y, x) in [(-3.2, 2.1), (3.2, -2.1)] {
                line(&[(-6.25, y), (x - 2.0, y)], false);
                line(&[(x + 2.0, y), (6.25, y)], false);
                paint::circle(painter, at + vec2(x, y), 2.0, 1.5, ink);
            }
        }
        Choice::Quit => {
            let centre = at + vec2(0.0, 0.5);
            paint::line(painter, &paint::arc(centre, 5.75, 0.12, 0.88), false, 1.5, ink);
            line(&[(0.0, -6.25), (0.0, -0.75)], false);
        }
        Choice::Pause => [-2.9, 2.9].into_iter().for_each(|x| line(&[(x, -5.0), (x, 5.0)], false)),
        Choice::Resume => line(&[(-3.6, -5.2), (5.0, 0.0), (-3.6, 5.2)], true),
        Choice::Lock => {
            paint::rounded(painter, Rect::from_min_max(at + vec2(-5.4, -0.9), at + vec2(5.4, 6.4)), 1.9, 1.5, ink);
            let mut bow = vec![at + vec2(-3.1, -0.9)];
            bow.extend(paint::arc(at + vec2(0.0, -3.3), 3.1, -0.25, 0.25));
            bow.push(at + vec2(3.1, -0.9));
            paint::line(painter, &bow, false, 1.5, ink);
        }
    }
}
