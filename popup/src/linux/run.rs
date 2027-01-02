//! The one window of an app on Linux. eframe brings it; this only rounds off the settings, which few desktops do for a window without a
//! frame.

use crate::desk;
use eframe::{egui, egui_glow, glow::{self, HasContext}};
use std::sync::{Arc, Mutex};
use winit::platform::x11::EventLoopBuilderExtX11;

/// As round as other windows are.
const ROUND: f32 = 12.0;

pub fn window_of(look: egui::ViewportBuilder, make: impl FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App> + 'static) -> Result<(), String> {
    if !desk::wait_for_screen() {
        return Err("There's no screen to open it on.".into());
    }
    let look = match desk::own_picture() {
        Some(icon) => look.with_icon(icon),
        None => look,
    };
    let options = eframe::NativeOptions { viewport: look.with_transparent(true), renderer: eframe::Renderer::Glow, event_loop_builder: Some(Box::new(|builder| _ = builder.with_x11())), ..Default::default() };
    eframe::run_native(desk::name(), options, Box::new(move |cc| Ok(Box::new(Rounded { app: make(cc), corners: Arc::default(), moves: false })))).map_err(|why| why.to_string())
}

pub fn soon() {}
/// eframe does that already.
pub fn share_clipboard() {}
pub fn hold(_: bool) {}

struct Rounded {
    app: Box<dyn eframe::App>,
    corners: Arc<Mutex<Option<(glow::Program, glow::VertexArray)>>>,
    /// The window was pressed, and goes along once the pointer moves.
    moves: bool,
}

impl eframe::App for Rounded {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        if desk::is_loose() {
            edges(ui);
        }
        if desk::is_spread() {
            let all = ui.ctx().content_rect();
            let corners = self.corners.clone();
            let cut = egui_glow::CallbackFn::new(move |info, painter| cut(painter.gl(), &corners, info.screen_size_px, ROUND * info.pixels_per_point));
            ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("the window's corners"))).add(egui::PaintCallback { rect: all, callback: Arc::new(cut) });
        }
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, input);
    }
    /// The apps move their window as soon as it's pressed anywhere, a button too. Here the desktop then takes the pointer, and the button
    /// never hears that it was let go of. So the window waits until the pointer really moves.
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        self.app.output_hook(ctx, output);
        let Some(root) = output.viewport_output.get_mut(&egui::ViewportId::ROOT) else { return };
        let many = root.commands.len();
        root.commands.retain(|command| !matches!(command, egui::ViewportCommand::StartDrag));
        self.moves |= root.commands.len() < many;
        let (down, far) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(from, to)| from.distance(to) > 4.0)));
        self.moves &= down;
        if self.moves && far {
            self.moves = false;
            root.commands.push(egui::ViewportCommand::StartDrag);
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        self.app.on_exit(gl);
    }
}

/// The big window has no frame, so it's pulled bigger by its own edges. They lie on top of everything, or the window would be moved.
fn edges(ui: &mut egui::Ui) {
    use egui::{CursorIcon, Rect, ResizeDirection as Way, Sense, ViewportCommand, pos2};
    const NEAR: f32 = 7.0;
    let all = ui.ctx().content_rect();
    let (l, r, t, b) = (all.left(), all.right(), all.top(), all.bottom());
    let (upright, flat, one, other) = (CursorIcon::ResizeVertical, CursorIcon::ResizeHorizontal, CursorIcon::ResizeNwSe, CursorIcon::ResizeNeSw);
    // The corners last, as they're on top.
    for (at, (way, icon, from, to)) in [
        (Way::North, upright, (l, t), (r, t + NEAR)),
        (Way::South, upright, (l, b - NEAR), (r, b)),
        (Way::West, flat, (l, t), (l + NEAR, b)),
        (Way::East, flat, (r - NEAR, t), (r, b)),
        (Way::NorthWest, one, (l, t), (l + 2.0 * NEAR, t + NEAR)),
        (Way::NorthEast, other, (r - 2.0 * NEAR, t), (r, t + NEAR)),
        (Way::SouthWest, other, (l, b - 2.0 * NEAR), (l + 2.0 * NEAR, b)),
        (Way::SouthEast, one, (r - 2.0 * NEAR, b - 2.0 * NEAR), (r, b)),
    ].into_iter().enumerate() {
        let edge = ui.interact(Rect::from_min_max(pos2(from.0, from.1), pos2(to.0, to.1)), egui::Id::new(("edge", at)), Sense::drag()).on_hover_cursor(icon);
        if edge.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(way));
        }
    }
}

/// Takes away what's outside the round corners, with a soft edge.
fn cut(gl: &glow::Context, made: &Mutex<Option<(glow::Program, glow::VertexArray)>>, size: [u32; 2], round: f32) {
    const ALL: &str = "#version 140\nvoid main() { vec2 at = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(at * 2.0 - 1.0, 0.0, 1.0); }";
    const CORNERS: &str = "#version 140\nuniform vec2 size; uniform float round_by; out vec4 ink;
        void main() { vec2 from = abs(gl_FragCoord.xy - size * 0.5) - size * 0.5 + round_by;
        float far = length(max(from, 0.0)) - round_by; ink = vec4(0.0, 0.0, 0.0, clamp(0.5 - far, 0.0, 1.0)); }";
    let mut made = made.lock().unwrap();
    unsafe {
        if made.is_none() {
            let Ok(program) = gl.create_program() else { return };
            for (kind, text) in [(glow::VERTEX_SHADER, ALL), (glow::FRAGMENT_SHADER, CORNERS)] {
                let Ok(part) = gl.create_shader(kind) else { return };
                gl.shader_source(part, text);
                gl.compile_shader(part);
                gl.attach_shader(program, part);
                gl.delete_shader(part);
            }
            gl.link_program(program);
            // Then the corners stay square, which is no reason to do without the window.
            let Some(points) = gl.create_vertex_array().ok().filter(|_| gl.get_program_link_status(program)) else { return };
            *made = Some((program, points));
        }
        let Some((program, points)) = *made else { return };
        gl.disable(glow::SCISSOR_TEST);
        gl.enable(glow::BLEND);
        gl.blend_func(glow::ZERO, glow::SRC_ALPHA);
        gl.use_program(Some(program));
        gl.uniform_2_f32(gl.get_uniform_location(program, "size").as_ref(), size[0] as f32, size[1] as f32);
        gl.uniform_1_f32(gl.get_uniform_location(program, "round_by").as_ref(), round);
        gl.bind_vertex_array(Some(points));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App as _;
    use egui::{Event, PointerButton, Pos2, ViewportCommand, pos2};

    /// Moves its window as soon as it's pressed, and lets nothing be copied.
    struct Pressed;
    impl eframe::App for Pressed {
        fn ui(&mut self, _: &mut egui::Ui, _: &mut eframe::Frame) {}
        fn output_hook(&mut self, _: &egui::Context, output: &mut egui::FullOutput) {
            output.platform_output.commands.clear();
        }
    }

    #[test]
    fn a_window_moves_once_the_pointer_does_and_the_app_sees_what_goes_out() {
        let ctx = egui::Context::default();
        let mut window = Rounded { app: Box::new(Pressed), corners: Arc::default(), moves: false };
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>| {
            time += 0.016;
            let pressed = events.iter().any(|event| matches!(event, Event::PointerButton { pressed: true, .. }));
            let mut out = ctx.run_ui(egui::RawInput { time: Some(time), events, ..Default::default() }, |ui| {
                ui.ctx().copy_text("secret".into());
                if pressed {
                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                }
            });
            window.output_hook(&ctx, &mut out);
            out.textures_delta.clear();
            assert!(out.platform_output.commands.is_empty(), "the app's own hook is passed on");
            out.viewport_output[&egui::ViewportId::ROOT].commands.iter().filter(|command| matches!(command, ViewportCommand::StartDrag)).count()
        };
        let button = |pos: Pos2, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let (at, far) = (pos2(50.0, 50.0), pos2(80.0, 50.0));
        // Just a click.
        assert_eq!(frame(vec![Event::PointerMoved(at), button(at, true)]) + frame(vec![]) + frame(vec![button(at, false)]) + frame(vec![Event::PointerMoved(far)]), 0);
        // Pulled along, and only told once.
        assert_eq!(frame(vec![Event::PointerMoved(at), button(at, true)]), 0);
        assert_eq!(frame(vec![Event::PointerMoved(far)]), 1);
        assert_eq!(frame(vec![Event::PointerMoved(at)]), 0);
    }
}
