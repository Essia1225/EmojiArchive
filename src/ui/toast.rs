//! 轻提示（Toast）：右下角浮层，显示约 2.6 秒（含末尾淡出）后自动消失。
//!
//! 用于反馈「已导入 N 张 / 跳过 M 张」「已复制」等操作结果。
//! 入场：从下方 8px 上移 + 淡入；末尾 0.16s 淡出并微微下沉。

use std::time::Instant;

use eframe::egui;

use crate::theme;
use crate::ui::motion::smoothstep;

/// 可见总时长（秒，包含最后的淡出）
const TTL_SECS: f32 = 2.6;
/// 入场 / 退场时长（秒）
const ENTER_SECS: f32 = 0.18;
const EXIT_SECS: f32 = 0.16;
/// 入场起始下移像素 / 退场下沉像素
const ENTER_RISE: f32 = 8.0;
const EXIT_DROP: f32 = 4.0;

/// 计算 Toast 当前帧的 `(不透明度 0..1, 向下偏移像素)`。
fn toast_motion(elapsed: f32) -> (f32, f32) {
    let enter_t = (elapsed / ENTER_SECS).clamp(0.0, 1.0);
    let enter = 1.0 - (1.0 - enter_t) * (1.0 - enter_t) * (1.0 - enter_t);
    let exit_k = ((TTL_SECS - elapsed) / EXIT_SECS).clamp(0.0, 1.0);
    let exit = smoothstep(exit_k);
    (
        (enter * exit).clamp(0.0, 1.0),
        (1.0 - enter) * ENTER_RISE + (1.0 - exit) * EXIT_DROP,
    )
}

pub struct Toast {
    pub text: String,
    born: Instant,
}

impl Toast {
    pub fn new(text: String) -> Self {
        Self {
            text,
            born: Instant::now(),
        }
    }
}

/// 绘制 Toast；过期后自动清空。
pub fn show(ctx: &egui::Context, toast: &mut Option<Toast>, p: &theme::Palette, radius: f32) {
    let Some(current) = toast.as_ref() else {
        return;
    };
    let elapsed = current.born.elapsed().as_secs_f32();
    if elapsed >= TTL_SECS {
        *toast = None;
        return;
    }

    let text = current.text.clone();
    let radius = radius.round().clamp(0.0, 24.0) as u8;
    let (alpha, dy) = toast_motion(elapsed);

    egui::Area::new(egui::Id::unique("emoji_archive_toast"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            let font = egui::FontId::proportional(13.0);
            let galley = ui.painter().layout_no_wrap(text, font, p.text_primary);
            let padding = egui::vec2(14.0, 8.0);
            let (rect, _) =
                ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::hover());

            let draw_rect = rect.translate(egui::vec2(0.0, dy));
            let mut painter = ui.painter().clone();
            painter.set_opacity(alpha);
            painter.rect_filled(draw_rect, radius, p.bg_card);
            painter.rect_stroke(
                draw_rect,
                radius,
                egui::Stroke::new(1.0, p.border),
                egui::StrokeKind::Inside,
            );
            painter.galley(draw_rect.min + padding, galley, p.text_primary);
        });

    // 入场 / 退场每帧续帧；中间静止期只在退场开始时唤醒一次。
    if elapsed < ENTER_SECS {
        ctx.request_repaint();
    } else {
        let remain = TTL_SECS - elapsed;
        if remain <= EXIT_SECS {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(
                (remain - EXIT_SECS).min(1.0),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_motion_fades_in_out_without_overshoot() {
        // 起始：完全透明、在最终位置下方 ENTER_RISE 处（此时还没进入退场阶段）
        let (a0, y0) = toast_motion(0.0);
        assert_eq!(a0, 0.0);
        assert!((y0 - ENTER_RISE).abs() < 1e-4);
        // 入场结束、静止期：完全显示且回位
        let (am, ym) = toast_motion(ENTER_SECS + 0.05);
        assert!((am - 1.0).abs() < 1e-4);
        assert_eq!(ym, 0.0);
        // 到期：完全透明（下沉一点），不出现负 alpha / 过冲
        let (ae, ye) = toast_motion(TTL_SECS);
        assert_eq!(ae, 0.0);
        assert!((ye - EXIT_DROP).abs() < 1e-4);
        // 退场中段处于半透明
        let (ah, _) = toast_motion(TTL_SECS - EXIT_SECS * 0.5);
        assert!(ah > 0.0 && ah < 1.0);
        // 入场阶段 alpha 单调升
        let mut prev = 0.0;
        for i in 0..=20 {
            let t = ENTER_SECS * i as f32 / 20.0;
            let (a, _) = toast_motion(t);
            assert!(a >= prev - 1e-6 && a <= 1.0);
            prev = a;
        }
        // 退场阶段 alpha 单调降
        let mut prev = 1.0;
        for i in 0..=20 {
            let t = (TTL_SECS - EXIT_SECS) + EXIT_SECS * i as f32 / 20.0;
            let (a, _) = toast_motion(t);
            assert!(a <= prev + 1e-6 && a >= 0.0);
            prev = a;
        }
    }
}
