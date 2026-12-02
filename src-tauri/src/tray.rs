use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalPosition, Manager, PhysicalPosition, WebviewWindowBuilder,
    WindowEvent, Wry,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static TRAY_CREATED: AtomicBool = AtomicBool::new(false);

/// Where the popover was last placed. A tray click that resolves to the same
/// spot closes the popover; a click on a different display moves it there.
static LAST_POPOVER_ORIGIN: Mutex<Option<(f64, f64)>> = Mutex::new(None);

const POPOVER_LABEL: &str = "tray-popover";
// Sizes below are logical (points on macOS, DIPs on Windows).
const POPOVER_WIDTH: f64 = 440.0;
const POPOVER_HEIGHT: f64 = 680.0;
/// Space between the tray icon and the popover.
const POPOVER_GAP: f64 = 4.0;
/// Minimum distance from the left/right edge of the display.
const POPOVER_EDGE_MARGIN: f64 = 8.0;

/// Toggle the tray popover on the display the user clicked.
/// The popover is pre-created at setup time (hidden), so this is always fast.
fn toggle_tray_popover(
    app: &AppHandle<Wry>,
    click_position: PhysicalPosition<f64>,
    tray_rect: &tauri::Rect,
) {
    let Some(window) = app.get_webview_window(POPOVER_LABEL) else {
        return;
    };

    let displays: Vec<Display> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| Display::from_monitor(m, SPACE))
        .collect();
    let origin = click_point(app, click_position).and_then(|click| {
        popover_origin(&displays, click, Some(tray_rect_physical(tray_rect)), SPACE)
    });

    let last = *LAST_POPOVER_ORIGIN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if window.is_visible().unwrap_or(false) && is_same_spot(last, origin) {
        let _ = window.hide();
        return;
    }

    if let Some((x, y)) = origin {
        // macOS: positions in points are display-independent. Passing a
        // physical position would be converted with the scale of the display
        // the popover is *currently* on, which is wrong when it moves between
        // a Retina (2x) and a non-Retina (1x) display.
        let _ = match SPACE {
            Space::Points => window.set_position(LogicalPosition::new(x, y)),
            Space::Physical => {
                window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32))
            }
        };
        *LAST_POPOVER_ORIGIN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((x, y));
    }
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("tray-popover-opened", ());
}

/// True when the popover would open where it already is (so the click means
/// "close"), or when the new spot is unknown (fall back to a plain toggle).
fn is_same_spot(last: Option<(f64, f64)>, new: Option<(f64, f64)>) -> bool {
    match (last, new) {
        (Some(a), Some(b)) => (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0,
        (_, None) => true,
        (None, Some(_)) => false,
    }
}

/// Extract physical x,y from a tauri::Position enum.
fn position_to_physical(pos: &tauri::Position) -> (f64, f64) {
    match pos {
        tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
        tauri::Position::Logical(l) => (l.x, l.y),
    }
}

/// Extract physical width,height from a tauri::Size enum.
fn size_to_physical(size: &tauri::Size) -> (f64, f64) {
    match size {
        tauri::Size::Physical(p) => (p.width as f64, p.height as f64),
        tauri::Size::Logical(l) => (l.width, l.height),
    }
}

fn tray_rect_physical(rect: &tauri::Rect) -> ScreenRect {
    let (x, y) = position_to_physical(&rect.position);
    let (w, h) = size_to_physical(&rect.size);
    ScreenRect { x, y, w, h }
}

// ---------------------------------------------------------------------------
// Multi-display placement
//
// All placement math runs in ONE global coordinate space whose origin is the
// top-left corner of the primary display:
//   * macOS: points. The "physical" values tao and tray-icon report on macOS
//     are each multiplied by the scale of the screen they came from (Retina =
//     2x, most external monitors = 1x), so they can't be compared across
//     displays. Points are macOS's native, uniform screen space.
//   * Windows/Linux: physical pixels, which the OS already reports as one
//     uniform virtual-desktop space.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Space {
    Points,
    Physical,
}

const SPACE: Space = if cfg!(target_os = "macos") {
    Space::Points
} else {
    Space::Physical
};

#[derive(Clone, Copy, Debug)]
struct ScreenRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl ScreenRect {
    fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Squared distance from a point to this rect (0 when inside).
    fn distance_sq(&self, px: f64, py: f64) -> f64 {
        let dx = (self.x - px).max(px - (self.x + self.w)).max(0.0);
        let dy = (self.y - py).max(py - (self.y + self.h)).max(0.0);
        dx * dx + dy * dy
    }

    fn scaled_down(&self, by: f64) -> ScreenRect {
        ScreenRect {
            x: self.x / by,
            y: self.y / by,
            w: self.w / by,
            h: self.h / by,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Display {
    /// Whole screen.
    bounds: ScreenRect,
    /// Screen minus menu bar / Dock / taskbar.
    work: ScreenRect,
    scale: f64,
}

impl Display {
    fn from_monitor(m: &tauri::Monitor, space: Space) -> Self {
        let raw_scale = m.scale_factor();
        let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
            raw_scale
        } else {
            1.0
        };
        // On macOS each monitor's values were produced as points x its own
        // scale, so dividing by that same scale gives back exact points.
        let div = match space {
            Space::Points => scale,
            Space::Physical => 1.0,
        };
        let (pos, size, work) = (m.position(), m.size(), m.work_area());
        Display {
            bounds: ScreenRect {
                x: pos.x as f64,
                y: pos.y as f64,
                w: size.width as f64,
                h: size.height as f64,
            }
            .scaled_down(div),
            work: ScreenRect {
                x: work.position.x as f64,
                y: work.position.y as f64,
                w: work.size.width as f64,
                h: work.size.height as f64,
            }
            .scaled_down(div),
            scale,
        }
    }
}

/// Cursor position at click time, in `SPACE`.
#[cfg(target_os = "macos")]
fn click_point(app: &AppHandle<Wry>, _event_position: PhysicalPosition<f64>) -> Option<(f64, f64)> {
    // The click position from tray-icon is scaled by the factor of the display
    // that was clicked, which is exactly what we don't know yet. NSEvent gives
    // the cursor in points with a bottom-left origin on the primary display;
    // flip it to the top-left origin used everywhere else.
    let primary = app.primary_monitor().ok().flatten()?;
    let scale = primary.scale_factor();
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let primary_height_pts = primary.size().height as f64 / scale;
    let p = objc2_app_kit::NSEvent::mouseLocation();
    Some((p.x, primary_height_pts - p.y))
}

/// Cursor position at click time, in `SPACE`.
#[cfg(not(target_os = "macos"))]
fn click_point(_app: &AppHandle<Wry>, event_position: PhysicalPosition<f64>) -> Option<(f64, f64)> {
    Some((event_position.x, event_position.y))
}

/// The display containing the point, or the nearest one when the point falls
/// in a gap between displays.
fn display_at(displays: &[Display], px: f64, py: f64) -> Option<Display> {
    displays
        .iter()
        .copied()
        .find(|d| d.bounds.contains(px, py))
        .or_else(|| {
            displays.iter().copied().min_by(|a, b| {
                a.bounds
                    .distance_sq(px, py)
                    .total_cmp(&b.bounds.distance_sq(px, py))
            })
        })
}

/// Top-left corner for the popover on the display that was clicked.
///
/// `click` is the cursor in `space`. `tray_physical` is the icon rect exactly
/// as tray-icon reports it (on macOS: points x the clicked display's scale).
fn popover_origin(
    displays: &[Display],
    click: (f64, f64),
    tray_physical: Option<ScreenRect>,
    space: Space,
) -> Option<(f64, f64)> {
    let display = display_at(displays, click.0, click.1)?;

    // Popover sizes are logical; convert them into `space` for this display.
    let k = match space {
        Space::Points => 1.0,
        Space::Physical => display.scale,
    };
    let (w, h) = (POPOVER_WIDTH * k, POPOVER_HEIGHT * k);
    let (gap, margin) = (POPOVER_GAP * k, POPOVER_EDGE_MARGIN * k);

    // Now that the clicked display is known, its scale converts the tray rect.
    // Ignore the rect if it still doesn't land on that display.
    let anchor = tray_physical
        .map(|r| match space {
            Space::Points => r.scaled_down(display.scale),
            Space::Physical => r,
        })
        .filter(|r| {
            let (cx, cy) = r.center();
            display.bounds.contains(cx, cy)
        })
        .unwrap_or(ScreenRect {
            x: click.0,
            y: click.1,
            w: 0.0,
            h: 0.0,
        });

    let (anchor_cx, anchor_cy) = anchor.center();
    // Open toward the middle of the screen: below a top menu bar or taskbar,
    // above a bottom taskbar.
    let open_below = anchor_cy < display.bounds.y + display.bounds.h / 2.0;
    let x = anchor_cx - w / 2.0;
    let y = if open_below {
        anchor.y + anchor.h + gap
    } else {
        anchor.y - h - gap
    };

    let area = display.work;
    Some((
        clamp_or_start(x, area.x + margin, area.x + area.w - w - margin),
        clamp_or_start(y, area.y, area.y + area.h - h),
    ))
}

/// Clamp into `[lo, hi]`. If the popover is bigger than the range, pin it to
/// `lo` so its top/left edge stays visible.
fn clamp_or_start(v: f64, lo: f64, hi: f64) -> f64 {
    if hi >= lo {
        v.clamp(lo, hi)
    } else {
        lo
    }
}

/// Restore the main window: back into the Dock/Cmd-Tab on macOS, then show + focus.
/// Every reopen path (tray menu, popover, frontend navigate-to) must go through
/// here so a window detached by ✕ comes back fully.
pub fn restore_main_window(app: &AppHandle<Wry>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);

    if let Some(window) = app.get_webview_window("main") {
        #[cfg(target_os = "windows")]
        let _ = window.set_skip_taskbar(false);
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Tauri command: show and focus the main application window.
/// Called from the tray popover's "Show AgentHarbor" button.
#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    restore_main_window(&app);
}

/// Tauri command: quit the app from tray popover actions.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

pub fn setup_tray(app: &AppHandle<Wry>, show: bool) -> tauri::Result<()> {
    if show && !TRAY_CREATED.load(Ordering::SeqCst) {
        let quit_item = MenuItem::with_id(app, "quit", "Quit AgentHarbor", true, None::<&str>)?;
        let open_item = MenuItem::with_id(app, "open", "Open AgentHarbor", true, None::<&str>)?;
        let deploy_item = MenuItem::with_id(app, "deploy", "Quick Deploy...", true, None::<&str>)?;
        let sync_item = MenuItem::with_id(app, "sync", "Sync Registry", true, None::<&str>)?;
        let separator = PredefinedMenuItem::separator(app)?;

        let menu = Menu::with_items(
            app,
            &[
                &open_item,
                &deploy_item,
                &sync_item,
                &separator,
                &quit_item,
            ],
        )?;

        // Pre-create the popover window (hidden, offscreen) so tray clicks are instant.
        // Without this, the first click creates a new WebviewWindow which loads the
        // entire React app — causing a visible lag and spinning cursor.
        let popover = WebviewWindowBuilder::new(
            app,
            POPOVER_LABEL,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("AgentHarbor")
        .inner_size(POPOVER_WIDTH, POPOVER_HEIGHT)
        .position(-9999.0, -9999.0) // offscreen until first show
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .visible(false)
        .skip_taskbar(true)
        .resizable(false)
        .build()?;

        // Auto-hide popover when it loses focus (user clicks outside).
        // This gives native menu-bar-app behavior: click tray to open,
        // click anywhere else to dismiss.
        let popover_for_blur = popover.clone();
        popover.on_window_event(move |event| {
            if let WindowEvent::Focused(false) = event {
                let _ = popover_for_blur.hide();
            }
        });

        let _tray = TrayIconBuilder::with_id("main-tray")
            .icon(app.default_window_icon().unwrap().clone())
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app: &AppHandle<Wry>, event| match event.id.as_ref() {
                "quit" => {
                    app.exit(0);
                }
                "open" => {
                    restore_main_window(app);
                }
                "deploy" => {
                    restore_main_window(app);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit("open-deploy-wizard", ());
                    }
                }
                "sync" => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.emit("sync-registry", ());
                    }
                }
                _ => {}
            })
            .on_tray_icon_event(|tray: &TrayIcon<Wry>, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    position,
                    rect,
                    ..
                } = event
                {
                    let app: &AppHandle<Wry> = tray.app_handle();
                    toggle_tray_popover(app, position, &rect);
                }
            })
            .build(app)?;

        TRAY_CREATED.store(true, Ordering::SeqCst);

        // Start background analytics refresh for instant tray data
        crate::analytics::commands::start_tray_background_refresh(app.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> ScreenRect {
        ScreenRect { x, y, w, h }
    }

    /// A display whose usable area is the screen minus a top bar of `top_bar`.
    fn display(x: f64, y: f64, w: f64, h: f64, top_bar: f64, scale: f64) -> Display {
        Display {
            bounds: rect(x, y, w, h),
            work: rect(x, y + top_bar, w, h - top_bar),
            scale,
        }
    }

    fn assert_origin(actual: Option<(f64, f64)>, expected: (f64, f64)) {
        let (x, y) = actual.expect("expected a popover origin");
        assert!(
            (x - expected.0).abs() < 1e-6 && (y - expected.1).abs() < 1e-6,
            "got ({x}, {y}), expected {expected:?}"
        );
    }

    fn fully_inside(d: &Display, origin: (f64, f64), w: f64, h: f64) -> bool {
        let (x, y) = origin;
        d.bounds.contains(x, y) && d.bounds.contains(x + w - 1.0, y + h - 1.0)
    }

    /// MacBook Retina (1512x982 pt @2x) with a 1080p external (@1x) on its right.
    fn mac_laptop_with_external_right() -> Vec<Display> {
        vec![
            display(0.0, 0.0, 1512.0, 982.0, 33.0, 2.0),
            display(1512.0, 0.0, 1920.0, 1080.0, 25.0, 1.0),
        ]
    }

    #[test]
    fn mac_click_on_external_display_opens_on_external_display() {
        let displays = mac_laptop_with_external_right();
        // Icon at 2985..3015 pt on the 1x external, so physical == points.
        let tray = rect(2985.0, 0.0, 30.0, 25.0);
        let origin = popover_origin(&displays, (3000.0, 10.0), Some(tray), Space::Points);
        assert_origin(origin, (3000.0 - 220.0, 25.0 + 4.0));
        assert!(fully_inside(&displays[1], origin.unwrap(), POPOVER_WIDTH, POPOVER_HEIGHT));
    }

    #[test]
    fn mac_click_on_retina_display_uses_its_own_scale() {
        let displays = mac_laptop_with_external_right();
        // Icon at 1000 pt on the 2x laptop is reported as 2000 "physical",
        // which would wrongly land on the external if read as points.
        let tray = rect(2000.0, 0.0, 60.0, 66.0);
        let origin = popover_origin(&displays, (1015.0, 10.0), Some(tray), Space::Points);
        assert_origin(origin, (1015.0 - 220.0, 33.0 + 4.0));
        assert!(fully_inside(&displays[0], origin.unwrap(), POPOVER_WIDTH, POPOVER_HEIGHT));
    }

    #[test]
    fn mac_external_left_of_primary_with_negative_coordinates() {
        let displays = vec![
            display(0.0, 0.0, 1512.0, 982.0, 33.0, 2.0),
            display(-1920.0, -98.0, 1920.0, 1080.0, 25.0, 1.0),
        ];
        // Icon near the external's right edge: popover is pushed left so it
        // stays on the external instead of spilling onto the laptop.
        let tray = rect(-200.0, -98.0, 30.0, 25.0);
        let origin = popover_origin(&displays, (-185.0, -90.0), Some(tray), Space::Points);
        assert_origin(origin, (-POPOVER_WIDTH - POPOVER_EDGE_MARGIN, -98.0 + 25.0 + 4.0));
        assert!(fully_inside(&displays[1], origin.unwrap(), POPOVER_WIDTH, POPOVER_HEIGHT));
    }

    #[test]
    fn mac_external_above_primary() {
        let displays = vec![
            display(0.0, 0.0, 1512.0, 982.0, 33.0, 2.0),
            display(0.0, -1080.0, 1920.0, 1080.0, 25.0, 1.0),
        ];
        let tray = rect(1000.0, -1080.0, 30.0, 25.0);
        let origin = popover_origin(&displays, (1015.0, -1070.0), Some(tray), Space::Points);
        assert_origin(origin, (1015.0 - 220.0, -1080.0 + 25.0 + 4.0));
        assert!(fully_inside(&displays[1], origin.unwrap(), POPOVER_WIDTH, POPOVER_HEIGHT));
    }

    #[test]
    fn tray_rect_not_on_clicked_display_falls_back_to_cursor() {
        let displays = mac_laptop_with_external_right();
        let stale_tray = rect(100.0, 0.0, 30.0, 25.0);
        let origin = popover_origin(&displays, (3000.0, 10.0), Some(stale_tray), Space::Points);
        // Anchored on the cursor x, just below the external's menu bar.
        assert_origin(origin, (3000.0 - 220.0, 25.0));
    }

    #[test]
    fn click_in_gap_between_displays_picks_nearest() {
        let displays = vec![
            display(0.0, 0.0, 1512.0, 982.0, 33.0, 2.0),
            display(1600.0, 0.0, 1920.0, 1080.0, 25.0, 1.0),
        ];
        let picked = display_at(&displays, 1580.0, 10.0).unwrap();
        assert!((picked.bounds.x - 1600.0).abs() < 1e-6);
    }

    #[test]
    fn windows_secondary_monitor_at_150_percent_opens_above_taskbar() {
        let primary = Display {
            bounds: rect(0.0, 0.0, 1920.0, 1080.0),
            work: rect(0.0, 0.0, 1920.0, 1032.0),
            scale: 1.0,
        };
        let secondary = Display {
            bounds: rect(1920.0, 0.0, 2560.0, 1440.0),
            work: rect(1920.0, 0.0, 2560.0, 1368.0),
            scale: 1.5,
        };
        let displays = vec![primary, secondary];
        let tray = rect(4300.0, 1380.0, 36.0, 48.0);
        let origin = popover_origin(&displays, (4318.0, 1400.0), Some(tray), Space::Physical);
        let (w, h) = (POPOVER_WIDTH * 1.5, POPOVER_HEIGHT * 1.5);
        let margin = POPOVER_EDGE_MARGIN * 1.5;
        // Pushed left to the edge margin and up to sit on the taskbar.
        assert_origin(origin, (1920.0 + 2560.0 - w - margin, 1368.0 - h));
        assert!(fully_inside(&secondary, origin.unwrap(), w, h));
    }

    #[test]
    fn popover_taller_than_screen_is_pinned_to_top() {
        let displays = vec![display(0.0, 0.0, 1024.0, 600.0, 25.0, 1.0)];
        let tray = rect(500.0, 0.0, 30.0, 25.0);
        let origin = popover_origin(&displays, (515.0, 10.0), Some(tray), Space::Points);
        assert_origin(origin, (515.0 - 220.0, 25.0));
    }

    #[test]
    fn no_displays_gives_no_origin() {
        assert!(popover_origin(&[], (0.0, 0.0), None, Space::Points).is_none());
    }

    #[test]
    fn same_spot_closes_and_new_display_moves() {
        assert!(is_same_spot(Some((10.0, 20.0)), Some((10.4, 20.0))));
        assert!(!is_same_spot(Some((10.0, 20.0)), Some((2000.0, 20.0))));
        assert!(!is_same_spot(None, Some((10.0, 20.0))));
        assert!(is_same_spot(Some((10.0, 20.0)), None));
    }
}
