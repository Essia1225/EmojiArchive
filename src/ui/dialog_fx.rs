//! 对话框开合动效的小工具：按窗口 key 记录「打开时刻」，给出 0..1 的入场进度，
//! 并把内容做淡入 + 从下轻轻上移。
//!
//! 只做打开动画；关闭仍是即时的（各对话框在 action/cancel 后当帧清空状态），
//! 这样不会出现「已关闭还在接收 Enter」或重复提交的问题。动画只是视觉层
//! （`with_visual_transform` 不改布局和命中区），入场期间输入框 / 按钮照常可点。

use std::collections::HashMap;

use eframe::egui;

/// 入场时长（秒）
pub const OPEN_SECS: f32 = 0.18;
/// 入场起始时内容相对最终位置的下移量（px），随后上移回位
pub const RISE_PX: f32 = 5.0;

/// 各对话框的入场进度状态。`key` 用固定字符串（不跟窗口标题变），放在 `AppState.dialog_fx`。
#[derive(Default)]
pub struct DialogFx {
    /// 窗口 key -> 首次出现的时刻（egui 秒）
    opened_at: HashMap<&'static str, f64>,
}

impl DialogFx {
    /// 该窗口这一帧的线性入场进度（0..1）。第一次调用记为打开时刻；
    /// 走满后记录**保留**（进度固定为 1）；关掉时由调用方 `forget` 清掉，
    /// 下次打开才会重新从 0 播。⚠ 不要在这里走满就移除记录：
    /// 窗口还开着时下一帧会被当成刚打开，进度从 0 重播 → 文字无限闪烁。
    pub fn progress(&mut self, ctx: &egui::Context, key: &'static str) -> f32 {
        let now = ctx.input(|i| i.time);
        let start = *self.opened_at.entry(key).or_insert(now);
        let raw = ((now - start) / OPEN_SECS as f64).clamp(0.0, 1.0) as f32;
        if raw < 1.0 {
            ctx.request_repaint();
        }
        raw
    }

    /// 动画还没播完就关掉时清掉记录：下一次打开重新从 0 播。
    pub fn forget(&mut self, key: &'static str) {
        self.opened_at.remove(key);
    }
}

/// 线性进度 → `(不透明度, 向下偏移 px)`：ease-out cubic，从透明 / 下方 `RISE_PX`
/// 处淡入上移，回到完全不透明与最终位置，不过冲。
pub fn fade_motion(raw: f32) -> (f32, f32) {
    let t = raw.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
    (eased, (1.0 - eased) * RISE_PX)
}

/// 在一个窗口的内容 Ui 里执行 `add_contents`：按进度整体淡入 + 从下方上移。
///
/// 只影响绘制（纯视觉变换），输入命中区仍在最终位置，不拦任何操作。
/// 走完后不做任何包装，直接执行原内容。
pub fn animated_ui<R>(
    ui: &mut egui::Ui,
    raw: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    if raw >= 1.0 {
        return add_contents(ui);
    }
    let (alpha, dy) = fade_motion(raw);
    let transform = egui::emath::TSTransform::from_translation(egui::vec2(0.0, dy));
    ui.with_visual_transform(transform, |ui| {
        ui.set_opacity(alpha);
        add_contents(ui)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_motion_eases_in_from_below_and_settles() {
        assert_eq!(fade_motion(0.0), (0.0, RISE_PX));
        assert_eq!(fade_motion(1.0), (1.0, 0.0));
        // 越界输入钳制在两端
        assert_eq!(fade_motion(-1.0), (0.0, RISE_PX));
        assert_eq!(fade_motion(2.0), (1.0, 0.0));
        // 单调：不透明度只增、偏移只减，且始终在有效范围内（无回弹）
        let mut prev = fade_motion(0.0);
        for i in 1..=30 {
            let cur = fade_motion(i as f32 / 30.0);
            assert!(cur.0 >= prev.0 && cur.0 <= 1.0);
            assert!(cur.1 <= prev.1 && cur.1 >= 0.0);
            prev = cur;
        }
        // ease-out：前四分之一时间已走过一半以上（入场干脆、不拖沓）
        assert!(fade_motion(0.25).0 > 0.5);
    }

    #[test]
    fn dialog_fx_stays_finished_and_starts_fresh_after_forget() {
        let ctx = egui::Context::default();
        let mut fx = DialogFx::default();
        ctx.input_mut(|i| i.time = 10.0);
        assert_eq!(fx.progress(&ctx, "delete"), 0.0);
        ctx.input_mut(|i| i.time = 10.0 + OPEN_SECS as f64 * 0.5);
        let half = fx.progress(&ctx, "delete");
        assert!((half - 0.5).abs() < 0.01, "half={half}");
        // 另一个窗口 key 各自独立从 0 开始
        assert_eq!(fx.progress(&ctx, "import"), 0.0);
        // 走满后必须保持 1：记录不能收掉，否则窗口还开着时下一帧会被当成刚打开 →
        // 进度 0→1→0 无限重播（所有对话框文字持续闪烁，2026-12-22 用户实测踩到）
        ctx.input_mut(|i| i.time = 20.0);
        assert_eq!(fx.progress(&ctx, "delete"), 1.0);
        assert_eq!(fx.progress(&ctx, "delete"), 1.0);
        ctx.input_mut(|i| i.time = 25.0);
        assert_eq!(fx.progress(&ctx, "delete"), 1.0);
        // 关闭后调用方 forget：同一时刻再开从头播（不会停在半截透明度）
        fx.forget("delete");
        assert_eq!(fx.progress(&ctx, "delete"), 0.0);
        fx.forget("delete");
        assert_eq!(fx.progress(&ctx, "delete"), 0.0);
        ctx.input_mut(|i| i.time = 25.0 + OPEN_SECS as f64 * 0.5);
        assert!((fx.progress(&ctx, "delete") - 0.5).abs() < 0.01);
    }
}
