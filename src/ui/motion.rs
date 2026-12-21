//! 时基动效小工具：阻尼弹簧的解析解推进。
//!
//! egui 自带的 `animate_value_with_time` 是固定时长线性插值，没有速度、不会过冲，
//! 也不适合「目标中途变化」的悬停 / 排序动画。这里的 `Spring` 只保存
//! 「当前位置 + 速度」，每帧按真实 dt 用解析解推进：
//! - 与帧率无关（60Hz / 144Hz 走同一条运动曲线）
//! - 目标可随时改，速度连续，不会重启
//! - 稳定后返回 false，调用方据此停止 `request_repaint`

use eframe::egui;

/// 弹簧手感参数（质量归一化）。
#[derive(Clone, Copy, Debug)]
pub struct SpringParams {
    /// 固有角频率 ω（rad/s），越大越快。
    pub omega: f32,
    /// 阻尼比 ζ：< 1 欠阻尼（会过冲回弹）；= 1 临界阻尼（最快且不过冲）。
    /// >= 1 时统一按临界阻尼计算。
    pub zeta: f32,
    /// 判稳位移阈值：离目标不超过它、且速度也足够小时，吸附到目标并停止。
    /// 缩放用无量纲小值（约 0.0004）；像素位置用 0.25px 左右。
    pub eps: f32,
    /// 判稳速度阈值（单位同 value / 秒）。
    pub speed_eps: f32,
}

/// 一维阻尼弹簧状态。
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

/// 单帧最多推进 0.1s：卡顿或休眠回来时动画直接收尾，不慢慢补播。
const MAX_DT: f32 = 0.1;

impl Spring {
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    fn is_settled(&self, target: f32, params: SpringParams) -> bool {
        (self.value - target).abs() <= params.eps && self.velocity.abs() <= params.speed_eps
    }

    /// 朝 `target` 推进 `dt` 秒。返回 `true` 表示还在动、还需要下一帧重绘。
    pub fn step(&mut self, target: f32, dt: f32, params: SpringParams) -> bool {
        if dt.is_finite() && dt > 0.0 {
            let t = dt.min(MAX_DT);
            let omega = params.omega.max(0.001);
            let d = self.value - target;
            let v0 = self.velocity;
            if params.zeta < 1.0 {
                // 欠阻尼：会越过目标，再以 ω_d 为频率来回衰减。
                let zeta = params.zeta.max(0.0);
                let omega_d = omega * (1.0 - zeta * zeta).max(0.0001).sqrt();
                let decay = (-zeta * omega * t).exp();
                let (sin, cos) = (omega_d * t).sin_cos();
                let c1 = d;
                let c2 = (v0 + zeta * omega * d) / omega_d;
                self.value = target + decay * (c1 * cos + c2 * sin);
                self.velocity = decay * (v0 * cos - (c1 * omega_d + zeta * omega * c2) * sin);
            } else {
                // 临界阻尼：从任意初始状态单调收向目标，不过冲。
                let decay = (-omega * t).exp();
                let c = v0 + omega * d;
                self.value = target + decay * (d + c * t);
                self.velocity = decay * (v0 - omega * c * t);
            }
        }
        if self.is_settled(target, params) {
            self.value = target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// 二维位置弹簧（egui 坐标），用于排序让位 / 松手回位等位移画。
#[derive(Clone, Copy, Debug)]
pub struct SpringPos {
    pub x: Spring,
    pub y: Spring,
}

impl SpringPos {
    pub fn new(pos: egui::Pos2) -> Self {
        Self {
            x: Spring::new(pos.x),
            y: Spring::new(pos.y),
        }
    }

    pub fn value(&self) -> egui::Pos2 {
        egui::pos2(self.x.value, self.y.value)
    }

    /// 朝 `target` 推进 `dt` 秒；返回 `true` 表示还有分量在动。
    pub fn step(&mut self, target: egui::Pos2, dt: f32, params: SpringParams) -> bool {
        let moving_x = self.x.step(target.x, dt, params);
        let moving_y = self.y.step(target.y, dt, params);
        moving_x || moving_y
    }
}

/// 把 0..1 的线性进度朝目标推进一步（走完全程需 `duration_secs` 秒），返回是否还在动。
/// 目标中途反转时从当前进度继续，不会跳回 0 或 1。
pub fn approach_progress(current: &mut f32, target: f32, dt: f32, duration_secs: f32) -> bool {
    if dt.is_finite() && dt > 0.0 && duration_secs > 0.0 {
        let step = dt / duration_secs;
        if *current < target {
            *current = (*current + step).min(target);
        } else if *current > target {
            *current = (*current - step).max(target);
        }
    }
    (*current - target).abs() > 1e-4
}

/// 0..1 线性进度 → 两端平滑的 S 曲线（淡入淡出不生硬、不过冲）。
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN: SpringParams = SpringParams {
        omega: 34.0,
        zeta: 0.40,
        eps: 0.0004,
        speed_eps: 0.02,
    };
    const OUT: SpringParams = SpringParams {
        omega: 38.0,
        zeta: 1.0,
        eps: 0.0004,
        speed_eps: 0.02,
    };

    /// 以固定帧时长推进，返回 (用时, 是否还在动)。
    fn run(spring: &mut Spring, target: f32, params: SpringParams, fps: f32) -> (f32, bool) {
        let dt = 1.0 / fps;
        let mut t = 0.0;
        loop {
            let moving = spring.step(target, dt, params);
            t += dt;
            if !moving || t > 2.0 {
                return (t, moving);
            }
        }
    }

    #[test]
    fn hover_in_overshoots_then_settles() {
        let mut s = Spring::new(1.0);
        let mut max = 0.0f32;
        let dt = 1.0 / 120.0;
        let mut t = 0.0;
        loop {
            let moving = s.step(1.04, dt, IN);
            t += dt;
            max = max.max(s.value);
            if !moving || t > 2.0 {
                break;
            }
        }
        // 有明显但不夸张的回弹：峰值超过目标 1.04，但不超过约 1.05
        assert!(max > 1.045, "peak={max}");
        assert!(max < 1.055, "peak={max}");
        assert_eq!(s.value, 1.04);
        assert!(t < 0.6, "settle took {t}s");
    }

    #[test]
    fn hover_out_returns_without_bouncing() {
        let mut s = Spring::new(1.04);
        let mut min = f32::MAX;
        let dt = 1.0 / 120.0;
        let mut t = 0.0;
        loop {
            let moving = s.step(1.0, dt, OUT);
            t += dt;
            min = min.min(s.value);
            if !moving || t > 2.0 {
                break;
            }
        }
        assert!(min >= 1.0, "overshot below 1.0: min={min}");
        assert_eq!(s.value, 1.0);
        assert_eq!(s.velocity, 0.0);
        assert!(t < 0.35, "settle took {t}s");
    }

    #[test]
    fn spring_is_frame_rate_independent() {
        let mut slow = Spring::new(1.0);
        let mut fast = Spring::new(1.0);
        // 都推进到 0.2s：30fps 走 6 整步；144fps 走 28 整步 + 一个零头
        for _ in 0..6 {
            slow.step(1.04, 1.0 / 30.0, IN);
        }
        for _ in 0..28 {
            fast.step(1.04, 1.0 / 144.0, IN);
        }
        fast.step(1.04, 0.2 - 28.0 / 144.0, IN);
        assert!(
            (slow.value - fast.value).abs() < 1e-4,
            "{} vs {}",
            slow.value,
            fast.value
        );
        assert!(
            (slow.velocity - fast.velocity).abs() < 1e-2,
            "{} vs {}",
            slow.velocity,
            fast.velocity
        );
    }

    #[test]
    fn settled_spring_reports_done_and_stays_put() {
        let mut s = Spring::new(1.0);
        let (_, moving) = run(&mut s, 1.0, OUT, 60.0);
        assert!(!moving);
        assert_eq!(s.value, 1.0);
        let _ = run(&mut s, 1.04, IN, 60.0);
        assert_eq!(s.value, 1.04);
        // 停稳后哪怕超长 dt 也不应再动
        assert!(!s.step(1.04, 3.0, IN));
        assert_eq!(s.value, 1.04);
    }

    #[test]
    fn interrupting_mid_flight_keeps_motion_continuous() {
        // 进入途中立刻移开：位置连续（不跳回 1.0），并最终落回 1.0
        let mut s = Spring::new(1.0);
        for _ in 0..3 {
            s.step(1.04, 1.0 / 60.0, IN);
        }
        let mid = s.value;
        assert!(mid > 1.0 && mid < 1.04);
        let next = s.step(1.0, 1.0 / 60.0, OUT);
        assert!(next);
        assert!(
            (s.value - mid).abs() < 0.01,
            "jumped from {mid} to {}",
            s.value
        );
        let (_, moving) = run(&mut s, 1.0, OUT, 60.0);
        assert!(!moving);
        assert_eq!(s.value, 1.0);
    }

    #[test]
    fn position_spring_uses_pixel_tolerance_and_settles() {
        let params = SpringParams {
            omega: 40.0,
            zeta: 1.0,
            eps: 0.25,
            speed_eps: 2.0,
        };
        let target = egui::pos2(120.0, 84.0);
        let mut p = SpringPos::new(egui::pos2(0.0, 0.0));
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        loop {
            let moving = p.step(target, dt, params);
            t += dt;
            if !moving || t > 2.0 {
                break;
            }
        }
        assert_eq!(p.value(), target);
        // 临界阻尼、约四分之一秒停稳（不能像缩放那样用 0.0004 的绝对阈值）
        assert!(t > 0.15, "settled too early: {t}s");
        assert!(t < 0.4, "settle took {t}s");
    }
}
