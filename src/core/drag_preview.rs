//! 跨窗口拖拽预览：拖动卡片**离开主窗口**后，用一个独立的置顶小浮窗显示缩略图。
//!
//! 为什么需要它：egui 画在主窗口里的预览（`Order::Tooltip`）本质上还是画在主窗口的
//! 图层上，光标一出主窗口边界就被裁剪 / 被别的窗口挡住。这里用 Win32 的 layered
//! window（`WS_EX_LAYERED`）+ `UpdateLayeredWindow` 画一个：
//! - 置顶（`WS_EX_TOPMOST`，始终在别的窗口之上）；
//! - 鼠标穿透（`WS_EX_TRANSPARENT`，`WindowFromPoint` 也会跳过它，不会干扰松手时找目标窗口）；
//! - 不激活、不进任务栏（`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`，不抢焦点，不影响正在拖的鼠标捕获）。
//!
//! 只负责「显示 + 跟随」：位置由调用方按光标（物理像素）与抓取偏移算出。
//! 主窗口内部的预览仍由 grid.rs 用 egui 画；出了窗口才切到这里。

/// 卡片底的 alpha（0..255）：与主窗口内 egui 预览的 120 一致
const BG_ALPHA: f32 = 120.0;
/// 缩略图的 alpha（0..255）：与主窗口内 egui 预览的白色 tint 130 一致
const IMG_ALPHA: f32 = 130.0;

#[cfg(windows)]
mod imp {
    use super::{BG_ALPHA, IMG_ALPHA};
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::sync::Once;

    use eframe::egui;
    use image::imageops::FilterType;
    use windows::core::w;
    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HDC,
        HBITMAP, HGDIOBJ, RGBQUAD, SelectObject,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, HWND_TOPMOST, RegisterClassW,
        SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
        ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// 系统光标位置（物理像素，屏幕坐标）。
    pub fn cursor_pos_px() -> Option<(i32, i32)> {
        let mut point = POINT::default();
        match unsafe { GetCursorPos(&mut point) } {
            Ok(()) => Some((point.x, point.y)),
            Err(_) => None,
        }
    }

    /// 系统光标是否已在主窗口客户区之外（与原先 main.rs 的 `cursor_outside_window` 同一判定：
    /// `viewport().inner_rect` 是 points，GetCursorPos 是物理像素，除以 ppp 后比较）。
    pub fn cursor_outside_window(ctx: &egui::Context) -> bool {
        let Some(rect) = ctx.input(|i| i.viewport().inner_rect) else {
            return false;
        };
        let Some((x, y)) = cursor_pos_px() else {
            return false;
        };
        let ppp = ctx.pixels_per_point();
        !rect.contains(egui::pos2(x as f32 / ppp, y as f32 / ppp))
    }

    fn ensure_class() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| unsafe {
            let hinstance = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                lpszClassName: w!("EmojiArchiveDragPreviewWindow"),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });
    }

    /// 解码后的缩略图 + 按 image_px 缓存好的缩放结果
    struct Decoded {
        path: PathBuf,
        rgba: image::RgbaImage,
        resized: Option<(u32, image::RgbaImage)>,
    }

    struct Preview {
        hwnd: HWND,
        hdc: HDC,
        bmp: Option<HBITMAP>,
        bits: *mut u8,
        w: i32,
        h: i32,
        visible: bool,
        decoded: Option<Decoded>,
    }

    /// 建一块 32bpp、top-down、RGB 的 DIB section。
    fn make_dib(w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // 负高度 = top-down，与 image 的行顺序一致
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [RGBQUAD::default()],
        };
        unsafe {
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
                return None;
            }
            Some((bmp, bits as *mut u8))
        }
    }

    impl Preview {
        fn create(size: i32) -> Option<Self> {
            ensure_class();
            unsafe {
                let hinstance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
                let size = size.max(8);
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE,
                    w!("EmojiArchiveDragPreviewWindow"),
                    w!("Emoji Archive drag preview"),
                    WS_POPUP,
                    0,
                    0,
                    size,
                    size,
                    None,
                    None,
                    Some(hinstance),
                    None,
                )
                .ok()?;
                let hdc = CreateCompatibleDC(None);
                if hdc.0.is_null() {
                    let _ = DestroyWindow(hwnd);
                    return None;
                }
                let mut preview = Self {
                    hwnd,
                    hdc,
                    bmp: None,
                    bits: std::ptr::null_mut(),
                    w: 0,
                    h: 0,
                    visible: false,
                    decoded: None,
                };
                if !preview.ensure_size(size) {
                    let _ = DestroyWindow(hwnd);
                    let _ = DeleteDC(hdc);
                    return None;
                }
                Some(preview)
            }
        }

        /// 需要的边长变了就重建 DIB（拿起的弹簧会微微改变卡片大小）。
        fn ensure_size(&mut self, size: i32) -> bool {
            let size = size.clamp(8, 1024);
            if self.w == size && self.bmp.is_some() {
                return true;
            }
            let Some((bmp, bits)) = make_dib(size, size) else {
                return false;
            };
            unsafe {
                let old = SelectObject(self.hdc, HGDIOBJ(bmp.0));
                if old.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    return false;
                }
                if let Some(old_bmp) = self.bmp.take() {
                    let _ = DeleteObject(HGDIOBJ(old_bmp.0));
                }
            }
            self.bmp = Some(bmp);
            self.bits = bits;
            self.w = size;
            self.h = size;
            true
        }

        fn hide(&mut self) {
            if self.visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.visible = false;
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn show(
            &mut self,
            image_path: &Path,
            center_px: (f32, f32),
            card_px: f32,
            img_px: f32,
            radius_px: f32,
            bg: egui::Color32,
        ) {
            let size = card_px.round().clamp(8.0, 1024.0) as i32;
            if !self.ensure_size(size) {
                return;
            }
            // 按路径缓存解码结果（拖动期间不会反复读盘）
            if self
                .decoded
                .as_ref()
                .map_or(true, |d| d.path != image_path)
            {
                self.decoded = image::open(image_path).ok().map(|img| Decoded {
                    path: image_path.to_path_buf(),
                    rgba: img.to_rgba8(),
                    resized: None,
                });
            }
            let want_px = img_px.round().clamp(4.0, 1024.0) as u32;
            if let Some(decoded) = self.decoded.as_mut() {
                if decoded
                    .resized
                    .as_ref()
                    .map_or(true, |(cached, _)| *cached != want_px)
                {
                    let (iw, ih) = (decoded.rgba.width().max(1), decoded.rgba.height().max(1));
                    let scale = (want_px as f32 / iw as f32).min(want_px as f32 / ih as f32);
                    let dw = ((iw as f32 * scale).round() as u32).max(1);
                    let dh = ((ih as f32 * scale).round() as u32).max(1);
                    decoded.resized = Some((
                        want_px,
                        image::imageops::resize(&decoded.rgba, dw, dh, FilterType::Triangle),
                    ));
                }
            }
            let resized = self
                .decoded
                .as_ref()
                .and_then(|d| d.resized.as_ref())
                .map(|(_, img)| img);

            let w = self.w;
            let h = self.h;
            if self.bits.is_null() {
                return;
            }
            let buf = unsafe {
                std::slice::from_raw_parts_mut(self.bits, (w as usize) * (h as usize) * 4)
            };
            compose(buf, w, h, bg, radius_px, resized);

            unsafe {
                let dest = POINT {
                    x: (center_px.0 - w as f32 / 2.0).round() as i32,
                    y: (center_px.1 - h as f32 / 2.0).round() as i32,
                };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let result = UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&dest),
                    Some(&size),
                    Some(self.hdc),
                    Some(&src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                if result.is_err() {
                    return;
                }
                if !self.visible {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    self.visible = true;
                }
                // 保持在最上层；位置交给 SetWindowPos 跟随（尺寸交给 UpdateLayeredWindow）
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    dest.x,
                    dest.y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    impl Drop for Preview {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
                if let Some(bmp) = self.bmp.take() {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                }
                if !self.hdc.0.is_null() {
                    let _ = DeleteDC(self.hdc);
                }
            }
        }
    }

    /// 把卡片合成进 DIB：圆角底（bg，alpha 120）+ 居中缩略图（alpha 130），预乘 BGRA。
    /// `img` 是已按目标尺寸缩放好的缩略图。
    fn compose(
        buf: &mut [u8],
        w: i32,
        h: i32,
        bg: egui::Color32,
        radius_px: f32,
        img: Option<&image::RgbaImage>,
    ) {
        buf.fill(0);
        if w <= 0 || h <= 0 || buf.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        let half_x = w as f32 / 2.0;
        let half_y = h as f32 / 2.0;
        let r = radius_px.max(0.0).min(half_x.min(half_y));
        let bg_a = BG_ALPHA / 255.0;
        let (br, bg_g, bb) = (bg.r() as f32, bg.g() as f32, bg.b() as f32);
        let img_alpha = IMG_ALPHA / 255.0;
        // 缩略图在卡片中的左上角（居中）
        let (img_x, img_y) = match img {
            Some(im) => (
                (w - im.width() as i32) / 2,
                (h - im.height() as i32) / 2,
            ),
            None => (0, 0),
        };
        for y in 0..h {
            for x in 0..w {
                // 圆角矩形的有符号距离 → 1px 抗锯齿覆盖度
                let px = x as f32 + 0.5 - half_x;
                let py = y as f32 + 0.5 - half_y;
                let qx = px.abs() - (half_x - r);
                let qy = py.abs() - (half_y - r);
                let dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                    + qx.max(qy).min(0.0)
                    - r;
                let coverage = (0.5 - dist).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                // 预乘 RGBA（0..255 量纲）：先铺半透明底
                let mut a = bg_a;
                let mut rr = br * bg_a;
                let mut gg = bg_g * bg_a;
                let mut bl = bb * bg_a;
                if let Some(im) = img {
                    let ix = x - img_x;
                    let iy = y - img_y;
                    if ix >= 0 && iy >= 0 && (ix as u32) < im.width() && (iy as u32) < im.height()
                    {
                        let p = im.get_pixel(ix as u32, iy as u32);
                        let sa = p[3] as f32 / 255.0 * img_alpha;
                        if sa > 0.0 {
                            rr = p[0] as f32 * sa + rr * (1.0 - sa);
                            gg = p[1] as f32 * sa + gg * (1.0 - sa);
                            bl = p[2] as f32 * sa + bl * (1.0 - sa);
                            a = sa + a * (1.0 - sa);
                        }
                    }
                }
                let i = ((y as usize) * (w as usize) + x as usize) * 4;
                buf[i] = (bl * coverage).round().clamp(0.0, 255.0) as u8;
                buf[i + 1] = (gg * coverage).round().clamp(0.0, 255.0) as u8;
                buf[i + 2] = (rr * coverage).round().clamp(0.0, 255.0) as u8;
                buf[i + 3] = (a * coverage * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    thread_local! {
        static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
    }

    /// 显示 / 更新跨窗口预览浮窗（在主窗口之外时调用）。参数都是物理像素。
    pub fn show(
        image_path: &Path,
        center_px: (f32, f32),
        card_px: f32,
        img_px: f32,
        radius_px: f32,
        bg: egui::Color32,
    ) {
        PREVIEW.with(|cell| {
            let mut guard = cell.borrow_mut();
            if guard.is_none() {
                match Preview::create(card_px.round() as i32) {
                    Some(preview) => *guard = Some(preview),
                    None => return,
                }
            }
            if let Some(preview) = guard.as_mut() {
                preview.show(image_path, center_px, card_px, img_px, radius_px, bg);
            }
        });
    }

    /// 隐藏浮窗（回到主窗口内 / 松手 / 取消拖动时调用）。
    pub fn hide() {
        PREVIEW.with(|cell| {
            if let Some(preview) = cell.borrow_mut().as_mut() {
                preview.hide();
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn composed_preview_is_premultiplied_and_rounded() {
            // 16×16 白底、全圆角（半径 8）→ 四角应透明，中心有底
            let mut buf = vec![0u8; 16 * 16 * 4];
            compose(&mut buf, 16, 16, egui::Color32::from_rgb(255, 255, 255), 8.0, None);
            let px = |x: usize, y: usize| {
                let i = (y * 16 + x) * 4;
                [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
            };
            assert_eq!(px(0, 0)[3], 0, "圆角外的角落必须透明");
            assert_eq!(px(15, 15)[3], 0);
            let center = px(8, 8);
            assert!(center[3] > 100, "中心应有半透明底，alpha={}", center[3]);
            // 预乘：任何通道都不能超过 alpha
            for p in buf.chunks_exact(4) {
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
            }
            // 叠一张不透明红图后：中心偏红、alpha 上升
            let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
            let mut buf2 = vec![0u8; 16 * 16 * 4];
            compose(&mut buf2, 16, 16, egui::Color32::from_rgb(0, 0, 0), 0.0, Some(&img));
            let i = (8 * 16 + 8) * 4;
            assert!(buf2[i + 2] > 120, "红色通道（DIB 的 R 在 +2）应在中心出现");
            assert!(buf2[i + 3] > center[3]);
        }
    }

    #[cfg(test)]
    mod layer_tests {
        use super::*;
        use windows::Win32::Foundation::POINT as WPoint;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, GetWindowRect, IsWindowVisible, WindowFromPoint, GWL_EXSTYLE,
        };

        #[test]
        #[ignore = "手动诊断：会在桌面短暂显示一个 layered 预览窗；cargo test drag_preview -- --ignored --nocapture"]
        fn layered_preview_window_has_right_styles_and_position() {
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-temp/drag_preview");
            let _ = std::fs::create_dir_all(&dir);
            let png = dir.join("preview_test.png");
            let img = image::RgbaImage::from_fn(32, 32, |x, y| {
                image::Rgba([(x * 8) as u8, (y * 8) as u8, 128, 255])
            });
            img.save(&png).unwrap();
            show(
                &png,
                (600.0, 400.0),
                96.0,
                80.0,
                6.0,
                egui::Color32::from_rgb(255, 255, 255),
            );
            let hwnd = PREVIEW
                .with(|cell| cell.borrow().as_ref().map(|p| p.hwnd))
                .expect("layered 预览窗未创建");
            unsafe {
                assert!(IsWindowVisible(hwnd).as_bool());
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                assert_ne!(style & WS_EX_LAYERED.0, 0, "缺 WS_EX_LAYERED");
                assert_ne!(style & WS_EX_TRANSPARENT.0, 0, "缺 WS_EX_TRANSPARENT");
                assert_ne!(style & WS_EX_TOOLWINDOW.0, 0, "缺 WS_EX_TOOLWINDOW");
                assert_ne!(style & WS_EX_TOPMOST.0, 0, "缺 WS_EX_TOPMOST");
                assert_ne!(style & WS_EX_NOACTIVATE.0, 0, "缺 WS_EX_NOACTIVATE");
                let mut r = windows::Win32::Foundation::RECT::default();
                GetWindowRect(hwnd, &mut r).unwrap();
                assert_eq!((r.left, r.top), (600 - 48, 400 - 48));
                assert_eq!((r.right - r.left, r.bottom - r.top), (96, 96));
                // 鼠标穿透：WindowFromPoint 不应该命中这个浮窗
                let hit = WindowFromPoint(WPoint { x: 600, y: 400 });
                assert_ne!(hit, hwnd, "layered 浮窗应鼠标穿透（WindowFromPoint 不应返回它）");
            }
            hide();
            let visible = PREVIEW.with(|cell| cell.borrow().as_ref().map(|p| p.visible));
            assert_eq!(visible, Some(false));
            let _ = std::fs::remove_file(&png);
        }
    }
}

#[cfg(windows)]
pub use imp::{cursor_outside_window, cursor_pos_px, hide, show};

#[cfg(not(windows))]
pub fn cursor_pos_px() -> Option<(i32, i32)> {
    None
}

#[cfg(not(windows))]
pub fn cursor_outside_window(_ctx: &eframe::egui::Context) -> bool {
    false
}

/// 显示 / 更新跨窗口预览浮窗。参数均为物理像素；`bg` 是卡片底色。
#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub fn show(
    _image_path: &std::path::Path,
    _center_px: (f32, f32),
    _card_px: f32,
    _img_px: f32,
    _radius_px: f32,
    _bg: eframe::egui::Color32,
) {
}

#[cfg(not(windows))]
pub fn hide() {}
