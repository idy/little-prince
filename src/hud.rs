//! The 2D layer over the scene, in 640×480 canvas coordinates: the title
//! with the source credits, planet banners, the score, the prompt bar and the
//! performance panel (FPS with a frame-time graph, CPU, memory, temperature).

use crate::achieve;
use crate::app::{App, Mode};
use crate::book;
use crate::dialog::Dialog;
use crate::gl::{rgb, rgba};
use crate::math::{clamp01, smooth};
use crate::menu::{Menu, Page, PauseItem, Setting, PAUSE, SETTINGS};
use crate::text::{s, Align, Fonts, Lang, Weight, T};
use crate::world::World;
use raylib_sys::{self as ffi, Camera2D, Color, Rectangle, RenderTexture2D, Vector2};
use std::cell::RefCell;

const CREAM: Color = rgb(0xFFF6E6);
const SOFT: Color = rgb(0xE6E4F2);
const LINK: Color = rgb(0xA8DCFF);
const GOLD: Color = rgb(0xF6C744);
const PANEL: Color = rgb(0x1C1830);

pub(crate) fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let rn = (r * 2.0 / w.min(h)).min(1.0);
    unsafe { ffi::DrawRectangleRounded(Rectangle { x, y, width: w, height: h }, rn, 8, c) };
}

fn ease_back(t: f32) -> f32 {
    let t = clamp01(t);
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// The slow-changing parts of the HUD (the prompt bar and the stats panel),
/// drawn into a texture four times a second instead of every frame: each
/// text and shape switch flushes raylib's batch, which costs milliseconds on
/// the handheld's GPU driver.
struct Cache {
    rt: RenderTexture2D,
    key: (u8, bool, bool, bool),
    at: f32,
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

/// Refreshes the cached layer; call outside any drawing mode, `k` being the
/// canvas zoom.
pub fn prepare(app: &App, k: f32) {
    if crate::prof::skip("hudcache") {
        return;
    }
    let (w, h) = ((640.0 * k).round() as i32, (480.0 * k).round() as i32);
    let key = (app.fx_level, app.show_stats, app.lang == Lang::Zh, app.mode == Mode::Title);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_some_and(|c| c.rt.texture.width != w || c.rt.texture.height != h) {
            if let Some(old) = c.take() {
                unsafe { ffi::UnloadRenderTexture(old.rt) };
            }
        }
        let cache = c.get_or_insert_with(|| Cache { rt: unsafe { ffi::LoadRenderTexture(w, h) }, key, at: -1.0 });
        if cache.key == key && app.clock - cache.at < 0.25 && cache.at >= 0.0 {
            return;
        }
        cache.key = key;
        cache.at = app.clock;
        unsafe {
            ffi::BeginTextureMode(cache.rt);
            ffi::ClearBackground(Color { r: 0, g: 0, b: 0, a: 0 });
            ffi::BeginMode2D(Camera2D {
                offset: Vector2 { x: 0.0, y: 0.0 },
                target: Vector2 { x: 0.0, y: 0.0 },
                rotation: 0.0,
                zoom: k,
            });
            // Keep the texture premultiplied, so it composites like the live HUD.
            ffi::rlSetBlendFactorsSeparate(0x0302, 0x0303, 1, 0x0303, 0x8006, 0x8006);
            ffi::BeginBlendMode(ffi::BlendMode::BLEND_CUSTOM_SEPARATE as i32);
        }
        if app.mode != Mode::Title {
            bar(app);
        }
        if app.show_stats {
            stats(app);
        }
        unsafe {
            ffi::EndBlendMode();
            ffi::EndMode2D();
            ffi::EndTextureMode();
        }
    });
}

fn blit_cache(panel: bool) {
    CACHE.with(|c| {
        if let Some(c) = c.borrow().as_ref() {
            let t = c.rt.texture;
            // Only the parts that hold something, not the whole screen: blending
            // a full-screen quad costs the handheld's GPU several milliseconds.
            let k = t.width as f32 / 640.0;
            let mut parts = vec![(0.0f32, 424.0f32, 640.0f32, 56.0f32)];
            if c.key.1 && panel {
                parts.push((4.0, 4.0, 230.0, 108.0));
            }
            unsafe {
                ffi::BeginBlendMode(ffi::BlendMode::BLEND_ALPHA_PREMULTIPLY as i32);
                for (x, y, w, h) in parts {
                    // The texture is upside down: rows are counted from the bottom.
                    let src = Rectangle { x: x * k, y: (480.0 - y - h) * k, width: w * k, height: -h * k };
                    ffi::DrawTexturePro(
                        t,
                        src,
                        Rectangle { x, y, width: w, height: h },
                        Vector2 { x: 0.0, y: 0.0 },
                        0.0,
                        rgb(0xFFFFFF),
                    );
                }
                ffi::EndBlendMode();
            }
        }
    });
}

pub fn draw(app: &App) {
    // Under an open book nothing else shows.
    let covered = app.book_covers();
    if !crate::prof::skip("hudlive") && !covered {
        match app.mode {
            Mode::Title => title(app),
            _ => play(app),
        }
    }
    crate::prof::mark("hud-live");
    // The ending hides the prompt bar and the panel too.
    if !crate::prof::skip("hudcache") && !covered && app.ending.is_none() {
        // A menu panel hides the performance panel rather than half covering it.
        blit_cache(app.menu.is_none());
    }
    if let Some(m) = &app.menu {
        if book::is_book(m.top().0) {
            book::draw(app);
        } else {
            menu(app, m);
        }
    }
    if app.menu.is_none() && app.mode == Mode::Play {
        if let Some(d) = &app.dialog {
            dialog(app, d);
        }
    }
    if app.quit_hold > 0.15 {
        let f = &app.fonts;
        let k = clamp01(app.quit_hold / 2.0);
        let label = s(T::HoldToQuit, app.lang);
        let w = (f.measure(label, 17.0, Weight::Text) + 48.0).max(220.0);
        rrect(320.0 - w / 2.0, 208.0, w, 60.0, 12.0, rgba(PANEL, 0.9));
        f.text(label, 320.0, 218.0, 17.0, CREAM, Align::Center);
        rrect(236.0, 248.0, 168.0, 7.0, 3.5, rgba(rgb(0xFFFFFF), 0.2));
        rrect(236.0, 248.0, 168.0 * k, 7.0, 3.5, rgb(0xFF8A7A));
    }
}

fn title(app: &App) {
    let f = &app.fonts;
    let l = app.lang;
    let t = app.mode_t;
    // The closed book floats in, and A opens it.
    book::cover(app, smooth(t / 0.8));
    if t > 1.0 {
        let pulse = 0.6 + 0.4 * (app.t * 3.2).sin();
        let label = s(T::PressStart, l);
        let w = f.measure(label, 20.0, Weight::Text) + 44.0;
        rrect(320.0 - w / 2.0, 318.0, w, 34.0, 17.0, rgba(PANEL, 0.35 * pulse + 0.3));
        f.middle(label, 320.0, 335.0, 20.0, rgba(CREAM, 0.3 * pulse + 0.7), Align::Center, Weight::Text);
    }

    // Where this comes from stays on the title screen.
    let a = smooth((t - 0.5) / 0.8);
    let note = wrap(f, s(T::TestNote, l), 15.0, 592.0);
    let h = 80.0 + note.len() as f32 * 19.0;
    let top = 476.0 - h;
    rrect(12.0, top, 616.0, h, 12.0, rgba(PANEL, 0.72 * a));
    f.shadowed(s(T::Credit, l), 320.0, top + 8.0, 16.0, rgba(CREAM, a), Align::Center, Weight::Text);
    f.shadowed(s(T::CreditUrl, l), 320.0, top + 29.0, 16.0, rgba(LINK, a), Align::Center, Weight::Text);
    f.shadowed(s(T::Book, l), 320.0, top + 51.0, 15.0, rgba(SOFT, a), Align::Center, Weight::Text);
    for (i, line) in note.iter().enumerate() {
        let y = top + 71.0 + i as f32 * 19.0;
        f.shadowed(line, 320.0, y, 15.0, rgba(SOFT, a * 0.9), Align::Center, Weight::Text);
    }
    let label = format!("Start · {}", s(T::Settings, l));
    let w = f.measure(&label, 15.0, Weight::Text) + 26.0;
    rrect(632.0 - w, 8.0, w, 28.0, 14.0, rgba(PANEL, 0.55));
    f.middle(&label, 619.0, 22.0, 15.0, rgba(CREAM, 0.9), Align::Right, Weight::Text);
}

/// Lines of text over the scene on a soft dark pill, centred from `y`, for
/// words that have to stay readable over a bright sky.
fn backed(f: &Fonts, lines: &[String], y: f32, size: f32, step: f32, color: Color) {
    let w = lines.iter().map(|t| f.measure(t, size, Weight::Text)).fold(0.0, f32::max) + 32.0;
    let h = lines.len() as f32 * step + 12.0 - (step - size);
    rrect(320.0 - w / 2.0, y - 6.0, w, h, (h / 2.0).min(14.0), rgba(PANEL, 0.5 * color.a as f32 / 255.0));
    for (i, line) in lines.iter().enumerate() {
        f.shadowed(line, 320.0, y + i as f32 * step, size, color, Align::Center, Weight::Text);
    }
}

fn play(app: &App) {
    let f = &app.fonts;
    let l = app.lang;
    let w = app.world();
    let (name, hint, _) = w.name();
    if app.ending.is_some() {
        ending(app);
        return;
    }

    let bt = app.planet_t;
    if app.mode == Mode::Play && bt < 5.5 {
        let k = ease_back(bt / 0.6);
        let out = 1.0 - smooth((bt - 4.2) / 0.9);
        let a = smooth(bt / 0.35) * out;
        let y = 116.0 + (1.0 - k) * -24.0;
        f.shadowed(s(name, l), 320.0, y, 28.0, rgba(CREAM, a), Align::Center, Weight::Display);
        let ha = smooth((bt - 0.4) / 0.5) * out;
        if ha > 0.01 {
            backed(f, &wrap(f, s(hint, l), 18.0, 500.0), y + 46.0, 18.0, 26.0, rgba(CREAM, ha));
        }
    }

    // A menu panel hides the score, which it would otherwise half cover.
    if app.menu.is_none() {
        score(app, w);
    }

    if app.mode == Mode::Play && !app.autoplay && app.dialog.is_none() && app.menu.is_none() && app.near_speaker() {
        let label = format!("A  {}", s(T::Talk, l));
        let w = f.measure(&label, 20.0, Weight::Text) + 40.0;
        rrect(320.0 - w / 2.0, 384.0, w, 36.0, 18.0, rgba(PANEL, 0.75));
        f.middle(&label, 320.0, 402.0, 20.0, CREAM, Align::Center, Weight::Text);
    }
    if app.autoplay {
        let a = 0.55 + 0.45 * (app.t * 2.5).sin();
        let text = s(T::Autoplay, l);
        let pw = f.measure(text, 15.0, Weight::Text) + 26.0;
        rrect(632.0 - pw, 48.0, pw, 28.0, 14.0, rgba(PANEL, 0.6));
        f.middle(text, 619.0, 62.0, 15.0, rgba(CREAM, 0.35 * a + 0.65), Align::Right, Weight::Text);
    } else if app.slot.is_some() && app.mode != Mode::Title && app.menu.is_none() {
        // The stardust carried, under the task.
        let text = format!("{} {}", s(T::Stardust, l), app.journey.stardust);
        let pw = f.measure(&text, 17.0, Weight::Text) + 40.0;
        rrect(632.0 - pw, 48.0, pw, 30.0, 15.0, rgba(PANEL, 0.72));
        let at = Vector2 { x: 632.0 - pw + 16.0, y: 63.0 };
        unsafe {
            ffi::DrawCircleGradient(at, 9.0, rgba(rgb(0xFFD36E), 0.6), rgba(rgb(0xFFD36E), 0.0));
            ffi::DrawPoly(at, 4, 4.5, app.t * 50.0, rgb(0xFFF4C8));
        }
        f.middle(&text, 619.0, 63.0, 17.0, CREAM, Align::Right, Weight::Text);
    }
    // Notices stack under the planet's name and task while they show, and
    // above them otherwise.
    let banner = app.mode == Mode::Play && app.planet_t < 5.5;
    let mut y = if banner { 232.0 } else { 104.0 };
    if let Some(&i) = app.toasts.first() {
        let t = app.toast_t;
        let a = smooth(t / 0.3) * (1.0 - smooth((t - 3.0) / 0.5));
        let text = format!("{} · {}", s(T::AchievementGot, l), s(achieve::ALL[i].name, l));
        let w = f.measure(&text, 17.0, Weight::Text) + 58.0;
        let ty = y - (1.0 - a) * 10.0;
        rrect(320.0 - w / 2.0, ty, w, 36.0, 18.0, rgba(PANEL, 0.85 * a));
        unsafe {
            ffi::DrawPoly(Vector2 { x: 320.0 - w / 2.0 + 21.0, y: ty + 18.0 }, 5, 8.5, app.t * 60.0, rgba(GOLD, a));
        }
        f.middle(&text, 330.0, ty + 18.0, 17.0, rgba(CREAM, a), Align::Center, Weight::Text);
        y += 46.0;
    }
    if app.journey.finished && app.free_t < 7.0 {
        let a = smooth(app.free_t / 0.6) * (1.0 - smooth((app.free_t - 6.0) / 1.0));
        let y = if banner { y + 6.0 } else { y.max(150.0) };
        backed(f, &[s(T::FreePlay, l).to_string()], y, 20.0, 26.0, rgba(GOLD, a));
    }
    if app.mode == Mode::Fly {
        let a = smooth(app.mode_t / 0.5) * (1.0 - smooth((app.mode_t - 3.2) / 0.6));
        if a > 0.01 {
            backed(f, &wrap(f, s(T::Warping, l), 20.0, 540.0), 392.0, 20.0, 27.0, rgba(CREAM, a));
        }
    }
}

/// The planet's task in a pill at the top right, popping when it grows.
fn score(app: &App, w: &World) {
    let f = &app.fonts;
    let l = app.lang;
    let text = progress(w, l);
    let pop = w.pop * w.pop;
    let base = if w.needs.iter().filter(|n| **n > 0).count() > 1 { 17.0 } else { 20.0 };
    let size = base * (1.0 + 0.3 * pop);
    let tw = f.measure(&text, size, Weight::Text);
    let pw = tw + 40.0;
    let h = 34.0 * (1.0 + 0.2 * pop);
    rrect(632.0 - pw, 8.0, pw, h, h / 2.0, rgba(PANEL, 0.72));
    unsafe {
        ffi::DrawPoly(Vector2 { x: 632.0 - pw + 16.0, y: 8.0 + h / 2.0 }, 5, 8.0 + pop * 3.0, app.t * 40.0, GOLD);
    }
    f.middle(&text, 632.0 - 13.0, 8.0 + h / 2.0, size, CREAM, Align::Right, Weight::Text);
}

/// The ending over the scene: dark bars at the top and bottom, and the
/// closing lines one after another.
fn ending(app: &App) {
    let f = &app.fonts;
    let l = app.lang;
    let e = app.ending.unwrap_or(0.0);
    let end = crate::app::ENDING;
    let k = smooth(e / 2.0) * (1.0 - smooth((e - end + 2.0) / 2.0));
    let bar = (56.0 * k) as i32;
    unsafe {
        // A soft shade over the scene under the closing lines.
        let shade = rgba(rgb(0x05060F), 0.6 * k);
        ffi::DrawRectangleGradientV(0, 330, 640, 150 - bar, rgba(shade, 0.0), shade);
        ffi::DrawRectangle(0, 0, 640, bar, rgba(rgb(0x05060F), 0.92));
        ffi::DrawRectangle(0, 480 - bar, 640, bar, rgba(rgb(0x05060F), 0.92));
    }
    let lines = [T::End1, T::End2, T::End3, T::End4];
    for (i, t) in lines.iter().enumerate() {
        let start = 3.0 + i as f32 * 4.5;
        let out = if i + 1 == lines.len() { end - 3.0 } else { start + 3.6 };
        let a = smooth((e - start) / 0.8) * (1.0 - smooth((e - out) / 0.8));
        if a > 0.01 {
            let lines = wrap(f, s(*t, l), 20.0, 560.0);
            let top = 414.0 - lines.len() as f32 * 30.0;
            for (k, line) in lines.iter().enumerate() {
                f.shadowed(line, 320.0, top + k as f32 * 30.0, 20.0, rgba(CREAM, a), Align::Center, Weight::Text);
            }
        }
    }
}

/// The prompt bar and the credit: they change only with the language and effects level.
fn bar(app: &App) {
    let f = &app.fonts;
    let l = app.lang;
    // The prompt bar.
    let fx = [T::FxLow, T::FxMid, T::FxHigh][app.fx_level as usize];
    let effects = format!("{} {}", s(T::Effects, l), s(fx, l));
    let items: [(&str, &str); 6] = [
        ("A", s(T::Jump, l)),
        ("X", s(T::Travel, l)),
        (s(T::RStick, l), s(T::Camera, l)),
        ("Y", &effects),
        ("Select", s(T::Journal, l)),
        ("Start", s(T::Menu, l)),
    ];
    let wide = |size: f32| {
        items
            .iter()
            .map(|(b, a)| f.measure(b, size, Weight::Text) + 12.0 + 5.0 + f.measure(a, size, Weight::Text))
            .sum::<f32>()
            + 12.0 * (items.len() as f32 - 1.0)
    };
    let size = (16.0 * 604.0 / wide(16.0)).min(16.0);
    let widths: Vec<(f32, f32)> = items
        .iter()
        .map(|(b, a)| (f.measure(b, size, Weight::Text) + 12.0, f.measure(a, size, Weight::Text)))
        .collect();
    let total: f32 = widths.iter().map(|(b, a)| b + 5.0 + a).sum::<f32>() + 12.0 * (items.len() as f32 - 1.0);
    let mut x = 320.0 - total / 2.0;
    let y = 462.0;
    rrect(x - 10.0, y - 15.0, total + 20.0, 30.0, 15.0, rgba(PANEL, 0.7));
    for ((b, a), (bw, aw)) in items.iter().zip(&widths) {
        rrect(x, y - 11.0, *bw, 22.0, 11.0, rgba(CREAM, 0.92));
        f.middle(b, x + bw / 2.0, y, size, PANEL, Align::Center, Weight::Text);
        x += bw + 5.0;
        f.middle(a, x, y, size, CREAM, Align::Left, Weight::Text);
        x += aw + 12.0;
    }
    f.shadowed(s(T::CreditShort, l), 632.0, 426.0, 15.0, rgba(SOFT, 0.85), Align::Right, Weight::Text);
}

/// The planet's task as its parts and how far each has come.
pub fn progress(w: &World, l: Lang) -> String {
    let parts: Vec<String> = (0..3)
        .filter(|&i| w.needs[i] > 0)
        .map(|i| format!("{} {}/{}", s(w.labels[i], l), w.parts[i], w.needs[i]))
        .collect();
    if parts.is_empty() {
        format!("{} {}", s(w.name().2, l), w.score)
    } else {
        parts.join(" · ")
    }
}

/// `h:mm:ss`, or `m:ss` under an hour.
pub fn clock(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    let (h, m, s) = (t / 3600, t / 60 % 60, t % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The statistics of the journey being played, as label and value.
fn statistics(app: &App) -> Vec<(String, String)> {
    let l = app.lang;
    let st = &app.journey.stats;
    let visited = app.journey.visited.iter().filter(|v| **v).count();
    vec![
        (s(T::PlayTime, l).into(), clock(st.time)),
        (s(T::Distance, l).into(), format!("{:.0} {}", st.distance, s(T::Metres, l))),
        (s(T::Jumps, l).into(), st.jumps.to_string()),
        (s(T::SunsetsSeen, l).into(), st.sunsets.to_string()),
        (s(T::SproutsPulled, l).into(), st.sprouts.to_string()),
        (s(T::Flights, l).into(), st.flights.to_string()),
        (s(T::Visited, l).into(), format!("{visited}/3")),
        (s(T::TasksDone, l).into(), format!("{}/3", app.journey.done.iter().filter(|d| **d).count())),
        (s(T::Stardust, l).into(), app.journey.stardust.to_string()),
        (s(T::Troubles, l).into(), st.troubles.to_string()),
    ]
}

/// A menu page over the scene: a panel with a title, its rows and the
/// buttons to use.
fn menu(app: &App, m: &Menu) {
    let f = &app.fonts;
    let l = app.lang;
    let (page, sel) = m.top();
    let key = |b: &str, t: T| format!("{b} {}", s(t, l));
    let (title, row_h, rows, hint): (T, f32, Vec<(String, String)>, String) = match page {
        // The book draws its own pages.
        Page::Journeys | Page::StarMap | Page::Chapter | Page::Journal => return,
        Page::Pause => {
            let rows = PAUSE
                .iter()
                .map(|p| {
                    let t = match p {
                        PauseItem::Resume => T::Resume,
                        PauseItem::Settings => T::Settings,
                        PauseItem::Statistics => T::Statistics,
                        PauseItem::SaveAndQuit => T::SaveQuit,
                    };
                    (s(t, l).to_string(), String::new())
                })
                .collect();
            (T::Paused, 44.0, rows, [key("A", T::Choose), key("B", T::Resume)].join("    "))
        }
        Page::Settings => {
            let on = |b: bool| s(if b { T::On } else { T::Off }, l).to_string();
            let rows = SETTINGS
                .iter()
                .map(|st| {
                    let (t, v) = match st {
                        Setting::Language => (T::Language, s(T::LangName, l).to_string()),
                        Setting::Effects => {
                            (T::Effects, s([T::FxLow, T::FxMid, T::FxHigh][app.fx_level as usize], l).into())
                        }
                        Setting::Performance => (T::Performance, on(app.show_stats)),
                        Setting::Volume => (T::Volume, format!("{}", app.settings.volume)),
                        Setting::Invert => (T::Invert, on(app.settings.invert)),
                    };
                    (s(t, l).to_string(), format!("<  {v}  >"))
                })
                .collect();
            (T::Settings, 40.0, rows, [format!("←→ {}", s(T::Change, l)), key("B", T::GoBack)].join("    "))
        }
        Page::Statistics => (T::Statistics, 31.0, statistics(app), key("B", T::GoBack)),
    };
    let w = 440.0;
    let h = 60.0 + rows.len() as f32 * row_h + 50.0;
    let (x, y) = (320.0 - w / 2.0, (240.0 - h / 2.0).max(8.0));
    unsafe { ffi::DrawRectangle(0, 0, 640, 480, rgba(PANEL, 0.45)) };
    rrect(x, y, w, h, 14.0, rgba(PANEL, 0.94));
    f.text(s(title, l), 320.0, y + 16.0, 22.0, CREAM, Align::Center);
    let selectable = page != Page::Statistics;
    for (i, (a, b)) in rows.iter().enumerate() {
        let ry = y + 60.0 + i as f32 * row_h;
        let cy = ry - 2.0 + (row_h - 4.0) / 2.0;
        let chosen = selectable && i == sel;
        if chosen {
            rrect(x + 12.0, ry - 2.0, w - 24.0, row_h - 4.0, 8.0, rgba(GOLD, 0.28));
        }
        let col = if chosen { rgb(0xFFFFFF) } else { CREAM };
        match page {
            Page::Pause => {
                f.middle(a, 320.0, cy, 20.0, col, Align::Center, Weight::Text);
            }
            _ => {
                let size = if page == Page::Statistics { 17.0 } else { 18.0 };
                f.middle(a, x + 28.0, cy, size, col, Align::Left, Weight::Text);
                f.middle(b, x + w - 28.0, cy, size, if chosen { GOLD } else { SOFT }, Align::Right, Weight::Text);
            }
        }
    }
    let (hint, col) = if app.store.failed { (s(T::SaveFailed, l).to_string(), rgb(0xFF8A7A)) } else { (hint, SOFT) };
    f.text(&hint, 320.0, y + h - 34.0, 16.0, col, Align::Center);
}

/// Punctuation a line may not begin with, and punctuation it may not end
/// with: each stays with the character beside it.
const NO_START: &str = "，。、；：！？）》」』”’…·";
const NO_END: &str = "（《「『“‘";

/// Breaks `text` into lines no wider than `width`: at spaces, or between
/// any two Chinese characters, keeping punctuation off the start of a line.
pub(crate) fn wrap(f: &Fonts, text: &str, size: f32, width: f32) -> Vec<String> {
    wrap_by(text, width, |t| f.measure(t, size, Weight::Text))
}

fn wrap_by(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut glue = false;
    for piece in text.split_inclusive(|c: char| c == ' ' || !c.is_ascii()) {
        let first = piece.chars().next().unwrap_or(' ');
        match pieces.last_mut() {
            Some(last) if glue || NO_START.contains(first) => last.push_str(piece),
            _ => pieces.push(piece.to_string()),
        }
        glue = piece.chars().last().is_some_and(|c| NO_END.contains(c));
    }
    let mut lines = Vec::new();
    let mut cur = String::new();
    for piece in &pieces {
        let next = format!("{cur}{piece}");
        if !cur.is_empty() && measure(next.trim_end()) > width {
            lines.push(cur.trim_end().to_string());
            cur = piece.trim_start().to_string();
        } else {
            cur = next;
        }
    }
    if !cur.trim().is_empty() {
        lines.push(cur.trim_end().to_string());
    }
    lines
}

/// A conversation: the speaker's name and the line so far, letter by
/// letter, in a panel low on the screen.
fn dialog(app: &App, d: &Dialog) {
    let f = &app.fonts;
    let l = app.lang;
    let Some(t) = d.lines.get(d.line) else { return };
    let (x, w) = (28.0, 584.0);
    let lines = wrap(f, s(*t, l), 22.0, w - 48.0);
    let h = 80.0 + lines.len() as f32 * 32.0;
    let y = 420.0 - h;
    rrect(x, y, w, h, 14.0, rgba(PANEL, 0.92));
    f.text(s(d.speaker, l), x + 24.0, y + 13.0, 18.0, GOLD, Align::Left);
    let mut left = d.shown as usize;
    for (i, line) in lines.iter().enumerate() {
        let part: String = line.chars().take(left).collect();
        left = left.saturating_sub(line.chars().count());
        f.text(&part, x + 24.0, y + 42.0 + i as f32 * 32.0, 22.0, CREAM, Align::Left);
    }
    if d.whole(l) {
        let pulse = 0.55 + 0.45 * (app.clock * 4.0).sin();
        let next = format!("A  {}", s(T::Next, l));
        f.text(&next, x + w - 24.0, y + h - 28.0, 16.0, rgba(SOFT, 0.4 * pulse + 0.6), Align::Right);
    }
}

fn opt(v: Option<f32>, digits: usize) -> String {
    v.map_or_else(|| "--".to_string(), |v| format!("{v:.digits$}"))
}

fn stats(app: &App) {
    let f = &app.fonts;
    let l = app.lang;
    let st = &app.stats;
    let n = st.now;
    let ms = st.frame_ms();
    let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
    let good = |fps: f32| {
        if fps >= 55.0 {
            rgb(0x7CF29A)
        } else if fps >= 30.0 {
            rgb(0xFFD36E)
        } else {
            rgb(0xFF6E6E)
        }
    };
    let (x, y) = (8.0, 8.0);
    rrect(x, y, 222.0, 100.0, 8.0, rgba(PANEL, 0.62));
    let w = f.text(&format!("{fps:.0}"), x + 9.0, y + 4.0, 20.0, good(fps), Align::Left);
    f.text("FPS", x + 12.0 + w, y + 11.0, 11.0, SOFT, Align::Left);
    f.text(&format!("{ms:.1} ms"), x + 82.0, y + 11.0, 11.0, SOFT, Align::Left);
    // Frame times, newest on the right; the line marks 16.7 ms.
    let (gx, gy, gw, gh) = (x + 136.0, y + 8.0, 78.0, 20.0);
    unsafe {
        ffi::DrawRectangleRec(Rectangle { x: gx, y: gy, width: gw, height: gh }, rgba(rgb(0xFFFFFF), 0.06));
        let bw = gw / 90.0;
        let start = 90 - st.frames.len().min(90);
        for (i, m) in st.frames.iter().rev().take(90).rev().enumerate() {
            let hh = (m / 33.3).min(1.0) * gh;
            let c = good(1000.0 / m.max(0.1));
            ffi::DrawRectangleRec(
                Rectangle { x: gx + (start + i) as f32 * bw, y: gy + gh - hh, width: bw.max(1.0), height: hh },
                rgba(c, 0.85),
            );
        }
        ffi::DrawRectangleRec(Rectangle { x: gx, y: gy + gh * 0.5, width: gw, height: 1.0 }, rgba(rgb(0xFFFFFF), 0.3));
    }
    let line = |row: f32, s: &str| {
        f.text(s, x + 9.0, y + 32.0 + row * 15.0, 11.0, CREAM, Align::Left);
    };
    line(0.0, &format!("CPU {}% × {}   {} {}%", opt(n.cpu, 0), n.cores, s(T::Proc, l), opt(n.cpu_self, 1)));
    line(1.0, &format!("{} {} {} / {} MB", s(T::Mem, l), s(T::Free, l), opt(n.mem_free_mb, 0), opt(n.mem_total_mb, 0)));
    let mut sys = format!("{} {} MB", s(T::Proc, l), opt(n.mem_self_mb, 0));
    if let Some(c) = n.temp_c {
        sys += &format!(" · {c:.0}°C");
    }
    if let Some(m) = n.mhz {
        sys += &format!(" · {m:.0} MHz");
    }
    line(2.0, &sys);
    let backend = match unsafe { ffi::rlGetVersion() } {
        v if v == ffi::rlGlVersion::RL_OPENGL_ES_30 as i32 => "GLES 3",
        v if v == ffi::rlGlVersion::RL_OPENGL_ES_20 as i32 => "GLES 2",
        _ => "OpenGL 3.3",
    };
    let backend = if cfg!(feature = "gizlet-os") { format!("{backend} · DRM") } else { backend.to_string() };
    let fx = [T::FxLow, T::FxMid, T::FxHigh][app.fx_level as usize];
    line(3.0, &format!("{backend} · 640×480 · {} {}", s(T::Effects, l), s(fx, l)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character as wide as the next, so lines break by count.
    fn by_chars(text: &str, width: usize) -> Vec<String> {
        wrap_by(text, width as f32, |t| t.chars().count() as f32)
    }

    #[test]
    fn keeps_punctuation_off_the_start_of_a_line() {
        let lines = by_chars("跳到毛毛虫身上让它变成蝴蝶，再去看看玫瑰", 13);
        assert_eq!(lines, ["跳到毛毛虫身上让它变成蝴", "蝶，再去看看玫瑰"]);
        for text in ["早上好……晚上好。这里转得太快", "原著：安托万·德·圣-埃克苏佩里《小王子》（1943）"]
        {
            for width in 2..text.chars().count() {
                for line in by_chars(text, width).iter().skip(1) {
                    let first = line.chars().next().unwrap();
                    assert!(!NO_START.contains(first), "{line:?} at {width}");
                }
                for line in by_chars(text, width) {
                    let last = line.chars().last().unwrap();
                    assert!(!NO_END.contains(last), "{line:?} at {width}");
                }
            }
        }
    }

    #[test]
    fn breaks_english_at_spaces() {
        let lines = by_chars("Watch three sunsets with the lamplighter", 16);
        assert_eq!(lines, ["Watch three", "sunsets with the", "lamplighter"]);
        assert_eq!(by_chars("", 10), Vec::<String>::new());
    }
}
