//! Modular Living Companion Engine (`Kibo`, `Mochi`, `Lumi`, `Kuro`).
//! Pure-CPU vector renderer with zero heap allocations per frame, 2D damped-spring
//! global screen eye-tracking, real Windows `GetLastInputInfo` idle/yawn/sleep/wake-up,
//! tactile petting & poking, WASAPI beat bounce, and a fixed 8-slot inline particle ring.

use egui::{Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};

use crate::state::SpringVal;

/// Linearly premultiplied RGBA guaranteeing `r, g, b <= a` for Win32 `UpdateLayeredWindow(AC_SRC_ALPHA)`.
#[inline]
pub fn premul_rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let aa = a as u32;
    let pr = ((r as u32 * aa + 127) / 255) as u8;
    let pg = ((g as u32 * aa + 127) / 255) as u8;
    let pb = ((b as u32 * aa + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(pr, pg, pb, a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotSkin {
    Kibo = 0,
    Mochi = 1,
    Lumi = 2,
    Kuro = 3,
}

impl MascotSkin {
    pub const ALL: [MascotSkin; 4] = [Self::Kibo, Self::Mochi, Self::Lumi, Self::Kuro];

    pub fn from_u32(v: u32) -> Self {
        match v % 4 {
            1 => Self::Mochi,
            2 => Self::Lumi,
            3 => Self::Kuro,
            _ => Self::Kibo,
        }
    }

    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn next(self) -> Self {
        Self::from_u32((self as u32 + 1) % 4)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kibo => "Kibo",
            Self::Mochi => "Mochi",
            Self::Lumi => "Lumi",
            Self::Kuro => "Kuro",
        }
    }

    pub fn upper_tag(self) -> &'static str {
        match self {
            Self::Kibo => "KIBO",
            Self::Mochi => "MOCHI",
            Self::Lumi => "LUMI",
            Self::Kuro => "KURO",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Kibo => "Cyber Visor Bot",
            Self::Mochi => "Liquid Jelly Blob",
            Self::Lumi => "Lantern Spirit",
            Self::Kuro => "Origami Owl",
        }
    }

    pub fn signature_rgb(self) -> [u8; 3] {
        match self {
            Self::Kibo => [56, 206, 255],
            Self::Mochi => [82, 232, 212],
            Self::Lumi => [164, 146, 255],
            Self::Kuro => [110, 198, 240],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepPhase {
    Awake,
    Yawning,
    Sleeping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotMood {
    Idle,
    Music,
    Focus,
    Break,
    Happy,
    Purring,
    Celebrating,
    Dizzy,
    Startled,
    Yawning,
    Sleeping,
    Overheated,
    CatchingFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    MusicNote,
    Heart,
    Sparkle,
    WaterDrop,
    SweatDrop,
    SleepZ,
    Exclaim,
}

#[derive(Debug, Clone, Copy)]
pub struct MascotParticle {
    pub active: bool,
    pub kind: ParticleKind,
    pub offset: Vec2,
    pub vel: Vec2,
    pub age: f32,
    pub lifetime: f32,
    pub color: [u8; 3],
    pub scale: f32,
}

impl MascotParticle {
    const fn empty() -> Self {
        Self {
            active: false,
            kind: ParticleKind::Sparkle,
            offset: Vec2::ZERO,
            vel: Vec2::ZERO,
            age: 0.0,
            lifetime: 1.0,
            color: [255, 255, 255],
            scale: 1.0,
        }
    }
}

/// Read-only environmental snapshot fed into `MascotState::tick` and `render_mascot`.
#[derive(Debug, Clone, Copy)]
pub struct MascotContext {
    pub global_cursor: Option<Pos2>,
    pub pod_center: Pos2,
    pub user_idle_sec: u32,
    pub is_late_night: bool,
    pub is_playing: bool,
    pub audio_peak: f32,
    pub pomo_running: bool,
    pub pomo_is_focus: bool,
    pub shelf_drag_hover: bool,
    pub cpu_percent: f32,
    pub ram_percent: u8,
    pub accent_rgb: [u8; 3],
}

impl Default for MascotContext {
    fn default() -> Self {
        Self {
            global_cursor: None,
            pod_center: Pos2::new(60.0, 60.0),
            user_idle_sec: 0,
            is_late_night: false,
            is_playing: false,
            audio_peak: 0.0,
            pomo_running: false,
            pomo_is_focus: false,
            shelf_drag_hover: false,
            cpu_percent: 12.0,
            ram_percent: 40,
            accent_rgb: [56, 189, 248],
        }
    }
}

pub const PARTICLE_POOL_SIZE: usize = 8;

/// Stateful companion physics, eye-tracking springs, sleep state machine, and 8-slot particle pool.
#[derive(Debug, Clone)]
pub struct MascotState {
    pub anim_time: f32,
    pub breath_phase: f32,
    pub blink_timer: f32,
    pub blink_progress: f32,

    // Smooth 2D damped springs for global desktop eye-tracking + micro head tilt
    pub eye_x: f32,
    pub eye_y: f32,
    pub eye_vx: f32,
    pub eye_vy: f32,
    pub head_tilt: f32,
    pub head_tilt_v: f32,
    last_cursor: Option<Pos2>,
    cursor_still_sec: f32,
    glance_target: Vec2,
    glance_timer: f32,

    // Organic elastic physics
    pub squash: SpringVal, // >0 stretches tall, <0 squashes wide
    pub hop_y: SpringVal,  // negative = lifted upward
    pub antenna_angle: f32,
    pub antenna_vel: f32,
    pub hem_phase: f32,
    pub wing_flap: f32,

    // Sleep / idle state machine
    pub sleep_phase: SleepPhase,
    pub yawn_timer: f32,
    pub startled_sec: f32,
    prev_idle_sec: u32,

    // Interactive states
    pub happy_sec: f32,
    pub wink_sec: f32,
    pub celebrate_sec: f32,
    pub celebrate_hops: u8,
    pub dizzy_sec: f32,
    pub purr_sec: f32,
    pub pet_rub: f32,
    last_pet_pos: Option<Pos2>,
    pet_heart_cooldown: f32,
    click_window_sec: f32,
    recent_clicks: u8,

    // Periodic ambient particle timers
    music_note_timer: f32,
    sleep_z_timer: f32,
    sweat_timer: f32,

    // Spontaneous idle micro-behaviors (zero-alloc, bounded duration so deep idle still sleeps)
    idle_quirk_timer: f32,
    pub idle_quirk_sec: f32,
    pub idle_quirk_kind: u8,

    // Fixed 8-slot inline particle ring (zero heap allocations!)
    pub particles: [MascotParticle; PARTICLE_POOL_SIZE],
    particle_cursor: usize,
}

impl Default for MascotState {
    fn default() -> Self {
        let mut squash = SpringVal::new(0.0);
        squash.set_params(260.0, 14.0);
        let mut hop_y = SpringVal::new(0.0);
        hop_y.set_params(290.0, 17.5);
        Self {
            anim_time: 0.0,
            breath_phase: 0.0,
            blink_timer: 2.7,
            blink_progress: 0.0,
            eye_x: 0.0,
            eye_y: 0.0,
            eye_vx: 0.0,
            eye_vy: 0.0,
            head_tilt: 0.0,
            head_tilt_v: 0.0,
            last_cursor: None,
            cursor_still_sec: 0.0,
            glance_target: Vec2::ZERO,
            glance_timer: 2.5,
            squash,
            hop_y,
            antenna_angle: 0.0,
            antenna_vel: 0.0,
            hem_phase: 0.0,
            wing_flap: 0.0,
            sleep_phase: SleepPhase::Awake,
            yawn_timer: 0.0,
            startled_sec: 0.0,
            prev_idle_sec: 0,
            happy_sec: 0.0,
            wink_sec: 0.0,
            celebrate_sec: 0.0,
            celebrate_hops: 0,
            dizzy_sec: 0.0,
            purr_sec: 0.0,
            pet_rub: 0.0,
            last_pet_pos: None,
            pet_heart_cooldown: 0.0,
            click_window_sec: 0.0,
            recent_clicks: 0,
            music_note_timer: 0.5,
            sleep_z_timer: 0.6,
            sweat_timer: 0.4,
            idle_quirk_timer: 5.2,
            idle_quirk_sec: 0.0,
            idle_quirk_kind: 0,
            particles: [MascotParticle::empty(); PARTICLE_POOL_SIZE],
            particle_cursor: 0,
        }
    }
}

impl MascotState {
    pub fn active_particle_count(&self) -> usize {
        self.particles.iter().filter(|p| p.active).count()
    }

    /// Returns a lightweight preview copy whose eye gaze and subtle head tilt track `cursor`
    /// relative to `origin` (used by multi-card Companion Gallery previews so each mascot eyes
    /// the pointer naturally from its own card center).
    pub fn preview_gaze_from(&self, origin: Pos2, cursor: Option<Pos2>) -> Self {
        let mut view = self.clone();
        if self.sleep_phase != SleepPhase::Sleeping && self.cursor_still_sec <= 3.5 {
            if let Some(cur) = cursor {
                let delta = cur - origin;
                let nx = (delta.x / 180.0).clamp(-1.0, 1.0);
                let ny = (delta.y / 140.0).clamp(-1.0, 1.0);
                let len = (nx * nx + ny * ny).sqrt();
                let (gx, gy) = if len > 1.0 { (nx / len, ny / len) } else { (nx, ny) };
                view.eye_x = gx;
                view.eye_y = gy;
                view.head_tilt = (gx * 0.14).clamp(-0.18, 0.18);
            }
        }
        view
    }

    pub fn spawn_particle(
        &mut self,
        kind: ParticleKind,
        offset: Vec2,
        vel: Vec2,
        lifetime: f32,
        color: [u8; 3],
        scale: f32,
    ) {
        // Prefer an inactive slot; otherwise overwrite ring slot (strictly bounded to 8)
        let slot = self
            .particles
            .iter()
            .position(|p| !p.active)
            .unwrap_or_else(|| {
                let idx = self.particle_cursor % PARTICLE_POOL_SIZE;
                self.particle_cursor = (idx + 1) % PARTICLE_POOL_SIZE;
                idx
            });
        self.particles[slot] = MascotParticle {
            active: true,
            kind,
            offset,
            vel,
            age: 0.0,
            lifetime: lifetime.max(0.25),
            color,
            scale,
        };
    }

    pub fn current_mood(&self, ctx: &MascotContext) -> MascotMood {
        if self.dizzy_sec > 0.0 {
            MascotMood::Dizzy
        } else if self.startled_sec > 0.0 {
            MascotMood::Startled
        } else if self.celebrate_sec > 0.0 {
            MascotMood::Celebrating
        } else if self.purr_sec > 0.0 {
            MascotMood::Purring
        } else if self.happy_sec > 0.0 {
            MascotMood::Happy
        } else if ctx.shelf_drag_hover {
            MascotMood::CatchingFile
        } else if self.sleep_phase == SleepPhase::Sleeping {
            MascotMood::Sleeping
        } else if self.sleep_phase == SleepPhase::Yawning {
            MascotMood::Yawning
        } else if ctx.cpu_percent >= 80.0 || ctx.ram_percent >= 85 {
            MascotMood::Overheated
        } else if ctx.is_playing {
            MascotMood::Music
        } else if ctx.pomo_running {
            if ctx.pomo_is_focus {
                MascotMood::Focus
            } else {
                MascotMood::Break
            }
        } else {
            MascotMood::Idle
        }
    }

    pub fn on_click(&mut self) {
        self.wake_if_sleeping(false);
        if self.click_window_sec > 0.0 {
            self.recent_clicks = self.recent_clicks.saturating_add(1);
        } else {
            self.recent_clicks = 1;
        }
        self.click_window_sec = 1.2;

        if self.recent_clicks >= 3 {
            self.dizzy_sec = 2.0;
            self.recent_clicks = 0;
            self.squash.velocity = -4.2;
            self.antenna_vel += 9.0;
            self.spawn_particle(
                ParticleKind::Sparkle,
                Vec2::new(-7.0, -7.5),
                Vec2::new(-4.0, -7.5),
                0.85,
                [246, 194, 76],
                0.85,
            );
            self.spawn_particle(
                ParticleKind::Sparkle,
                Vec2::new(7.0, -7.5),
                Vec2::new(4.0, -7.5),
                0.85,
                [56, 206, 255],
                0.85,
            );
        } else {
            self.happy_sec = 1.35;
            self.wink_sec = 0.45;
            self.hop_y.velocity = -92.0;
            self.squash.velocity = 4.5;
            self.antenna_vel += 5.0;
            self.wing_flap = 1.0;
            self.spawn_particle(
                ParticleKind::Sparkle,
                Vec2::new(8.0, -7.5),
                Vec2::new(3.5, -8.5),
                0.8,
                [246, 210, 96],
                0.9,
            );
        }
    }

    /// Accumulates back-and-forth cursor movement across the Companion Pod for tactile petting.
    pub fn on_hover_move(&mut self, pos: Pos2) {
        if let Some(prev) = self.last_pet_pos {
            let dist = (pos - prev).length();
            if dist > 0.8 && dist < 80.0 {
                self.pet_rub = (self.pet_rub + dist).min(160.0);
                self.antenna_vel += (pos.x - prev.x).clamp(-6.0, 6.0) * 0.45;
                if self.pet_rub >= 26.0 {
                    self.wake_if_sleeping(false);
                    self.purr_sec = 1.15;
                    self.squash.velocity += ((pos.x - prev.x).signum() * 1.4).clamp(-2.5, 2.5);
                    if self.pet_heart_cooldown <= 0.0 {
                        self.pet_heart_cooldown = 0.32;
                        let side = if (self.anim_time * 7.0).sin() >= 0.0 { 1.0 } else { -1.0 };
                        self.spawn_particle(
                            ParticleKind::Heart,
                            Vec2::new(side * 6.5, -7.5),
                            Vec2::new(side * 3.8, -8.0),
                            0.95,
                            [251, 113, 148],
                            0.92,
                        );
                    }
                }
            }
        }
        self.last_pet_pos = Some(pos);
    }

    pub fn clear_hover_pet(&mut self) {
        self.last_pet_pos = None;
    }

    pub fn on_water_logged(&mut self) {
        self.wake_if_sleeping(false);
        self.happy_sec = 1.6;
        self.hop_y.velocity = -85.0;
        self.squash.velocity = 4.0;
        self.spawn_particle(
            ParticleKind::WaterDrop,
            Vec2::new(-6.5, -6.5),
            Vec2::new(-4.5, -8.5),
            0.9,
            [56, 206, 255],
            0.9,
        );
        self.spawn_particle(
            ParticleKind::WaterDrop,
            Vec2::new(7.0, -7.0),
            Vec2::new(4.2, -9.0),
            0.95,
            [92, 232, 248],
            0.85,
        );
        self.spawn_particle(
            ParticleKind::Sparkle,
            Vec2::new(0.0, -9.5),
            Vec2::new(0.0, -6.5),
            0.8,
            [246, 210, 96],
            0.8,
        );
    }

    pub fn on_todo_done(&mut self) {
        self.wake_if_sleeping(false);
        self.happy_sec = 1.4;
        self.hop_y.velocity = -72.0;
        self.squash.velocity = 3.2;
        self.wing_flap = 0.85;
        self.spawn_particle(
            ParticleKind::Sparkle,
            Vec2::new(6.5, -8.0),
            Vec2::new(3.0, -8.0),
            0.85,
            [246, 204, 86],
            0.9,
        );
    }

    pub fn on_focus_complete(&mut self) {
        self.wake_if_sleeping(false);
        self.celebrate_sec = 2.6;
        self.celebrate_hops = 3;
        self.hop_y.velocity = -110.0;
        self.squash.velocity = 5.2;
        self.wing_flap = 1.2;
        for &(ox, vx, col) in &[
            (-7.5_f32, -4.5_f32, [246, 202, 76]),
            (0.0, 0.5, [66, 224, 166]),
            (7.5, 4.5, [56, 206, 255]),
        ] {
            self.spawn_particle(
                ParticleKind::Sparkle,
                Vec2::new(ox, -8.0),
                Vec2::new(vx, -8.5),
                0.95,
                col,
                0.95,
            );
        }
    }

    pub fn on_skin_changed(&mut self, skin: MascotSkin) {
        self.wake_if_sleeping(false);
        self.happy_sec = 1.4;
        self.hop_y.velocity = -95.0;
        self.squash.velocity = 4.6;
        self.wing_flap = 1.0;
        let rgb = skin.signature_rgb();
        self.spawn_particle(
            ParticleKind::Sparkle,
            Vec2::new(-7.0, -7.5),
            Vec2::new(-4.0, -8.0),
            0.85,
            rgb,
            0.88,
        );
        self.spawn_particle(
            ParticleKind::Sparkle,
            Vec2::new(7.0, -7.5),
            Vec2::new(4.0, -8.0),
            0.85,
            [246, 210, 96],
            0.88,
        );
    }

    fn wake_if_sleeping(&mut self, startled: bool) {
        if self.sleep_phase != SleepPhase::Awake {
            self.sleep_phase = SleepPhase::Awake;
            self.yawn_timer = 0.0;
            if startled {
                self.startled_sec = 1.0;
                self.hop_y.velocity = -105.0;
                self.squash.velocity = 5.0;
                self.antenna_vel += 7.0;
                self.spawn_particle(
                    ParticleKind::Exclaim,
                    Vec2::new(7.5, -8.5),
                    Vec2::new(2.2, -6.5),
                    0.85,
                    [252, 196, 68],
                    0.95,
                );
            }
        }
    }

    /// True whenever eye springs, hops, particles, petting, or music need responsive 30–60 FPS.
    pub fn needs_high_fps(&self, is_playing: bool) -> bool {
        if is_playing {
            return true;
        }
        if self.active_particle_count() > 0 {
            return true;
        }
        if self.happy_sec > 0.0
            || self.purr_sec > 0.0
            || self.celebrate_sec > 0.0
            || self.dizzy_sec > 0.0
            || self.startled_sec > 0.0
            || self.idle_quirk_sec > 0.0
            || self.sleep_phase == SleepPhase::Yawning
        {
            return true;
        }
        if self.squash.is_moving(0.0) || self.hop_y.is_moving(0.0) {
            return true;
        }
        if self.eye_vx.abs() > 0.04
            || self.eye_vy.abs() > 0.04
            || self.antenna_vel.abs() > 0.06
            || self.blink_progress > 0.0
        {
            return true;
        }
        false
    }

    pub fn tick(&mut self, dt_raw: f32, ctx: &MascotContext) {
        let dt = dt_raw.clamp(0.0, 0.05);
        self.anim_time += dt;

        // Breathing & secondary cloth/wing waves
        let overheated = ctx.cpu_percent >= 80.0 || ctx.ram_percent >= 85;
        let breath_rate = if overheated {
            5.8
        } else if self.sleep_phase == SleepPhase::Sleeping {
            1.35
        } else if ctx.is_playing {
            3.2
        } else {
            2.1
        };
        self.breath_phase = (self.breath_phase + dt * breath_rate) % std::f32::consts::TAU;
        self.hem_phase = (self.hem_phase + dt * (2.6 + ctx.audio_peak * 4.5)) % std::f32::consts::TAU;
        if self.wing_flap > 0.0 {
            self.wing_flap = (self.wing_flap - dt * 2.4).max(0.0);
        }

        // Timers decay
        self.happy_sec = (self.happy_sec - dt).max(0.0);
        self.wink_sec = (self.wink_sec - dt).max(0.0);
        self.celebrate_sec = (self.celebrate_sec - dt).max(0.0);
        self.dizzy_sec = (self.dizzy_sec - dt).max(0.0);
        self.purr_sec = (self.purr_sec - dt).max(0.0);
        self.startled_sec = (self.startled_sec - dt).max(0.0);
        self.idle_quirk_sec = (self.idle_quirk_sec - dt).max(0.0);
        self.pet_heart_cooldown = (self.pet_heart_cooldown - dt).max(0.0);
        self.pet_rub = (self.pet_rub - dt * 28.0).max(0.0);
        if self.click_window_sec > 0.0 {
            self.click_window_sec = (self.click_window_sec - dt).max(0.0);
            if self.click_window_sec == 0.0 {
                self.recent_clicks = 0;
            }
        }

        // Celebration multi-hop
        if self.celebrate_sec > 0.0 && self.celebrate_hops > 0 && self.hop_y.value.abs() < 0.8 && self.hop_y.velocity.abs() < 6.0 {
            self.celebrate_hops -= 1;
            self.hop_y.velocity = -95.0;
            self.squash.velocity = 4.2;
            self.wing_flap = 1.0;
        }

        // Idle -> Yawn (2.2s) -> Sleeping -> startled wake-up state machine
        let should_drowse = ctx.user_idle_sec >= 180
            || (ctx.is_late_night && !ctx.is_playing && !ctx.pomo_running && ctx.user_idle_sec >= 25);
        let woke_by_input = ctx.user_idle_sec == 0 && self.prev_idle_sec > 0;
        if woke_by_input && self.sleep_phase != SleepPhase::Awake {
            self.wake_if_sleeping(true);
        } else if !should_drowse && self.sleep_phase != SleepPhase::Awake {
            self.wake_if_sleeping(self.sleep_phase == SleepPhase::Sleeping && self.prev_idle_sec >= 2);
        } else if should_drowse {
            match self.sleep_phase {
                SleepPhase::Awake => {
                    self.sleep_phase = SleepPhase::Yawning;
                    self.yawn_timer = 2.2;
                }
                SleepPhase::Yawning => {
                    self.yawn_timer -= dt;
                    if self.yawn_timer <= 0.0 {
                        self.sleep_phase = SleepPhase::Sleeping;
                    }
                }
                SleepPhase::Sleeping => {}
            }
        }
        self.prev_idle_sec = ctx.user_idle_sec;

        // Natural blinking
        self.blink_timer -= dt;
        if self.blink_timer <= 0.0 {
            self.blink_progress += dt * 7.5;
            if self.blink_progress >= 1.0 {
                self.blink_progress = 0.0;
                self.blink_timer = 2.5 + (self.anim_time * 1.37).sin().abs() * 2.6;
            }
        }

        // Global screen cursor eye-tracking with subtle idle glances when cursor is completely still
        let (tgt_ex, tgt_ey) = if self.sleep_phase == SleepPhase::Sleeping {
            (0.0, 0.25)
        } else if let Some(cur) = ctx.global_cursor {
            let moved = self
                .last_cursor
                .map(|p| (cur - p).length() > 1.5)
                .unwrap_or(true);
            if moved {
                self.last_cursor = Some(cur);
                self.cursor_still_sec = 0.0;
            } else {
                self.cursor_still_sec = (self.cursor_still_sec + dt).min(30.0);
            }

            if self.cursor_still_sec > 3.5 {
                self.glance_timer -= dt;
                if self.glance_timer <= 0.0 {
                    self.glance_timer = 2.4 + (self.anim_time * 2.1).cos().abs() * 2.2;
                    let a = self.anim_time * 3.7;
                    self.glance_target = Vec2::new(a.sin() * 0.45, (a * 0.7).cos() * 0.28);
                }
                (self.glance_target.x, self.glance_target.y)
            } else {
                let delta = cur - ctx.pod_center;
                // Smooth soft-saturation mapping across entire desktop monitor
                let nx = (delta.x / 180.0).clamp(-1.0, 1.0);
                let ny = (delta.y / 140.0).clamp(-1.0, 1.0);
                let len = (nx * nx + ny * ny).sqrt();
                if len > 1.0 {
                    (nx / len, ny / len)
                } else {
                    (nx, ny)
                }
            }
        } else {
            (0.0, 0.0)
        };

        // 2D damped spring integration for eye_x, eye_y, head_tilt
        let eye_k = 135.0_f32;
        let eye_d = 18.5_f32;
        self.eye_vx += ((tgt_ex - self.eye_x) * eye_k - self.eye_vx * eye_d) * dt;
        self.eye_vy += ((tgt_ey - self.eye_y) * eye_k - self.eye_vy * eye_d) * dt;
        self.eye_x = (self.eye_x + self.eye_vx * dt).clamp(-1.0, 1.0);
        self.eye_y = (self.eye_y + self.eye_vy * dt).clamp(-1.0, 1.0);

        // Spontaneous charming micro-behaviors while awake & user is active (sleeps cleanly when AFK)
        if self.sleep_phase == SleepPhase::Awake
            && self.cursor_still_sec < 12.0
            && self.idle_quirk_sec <= 0.0
            && self.dizzy_sec <= 0.0
        {
            self.idle_quirk_timer -= dt;
            if self.idle_quirk_timer <= 0.0 {
                self.idle_quirk_timer = 5.6 + (self.anim_time * 1.93).sin().abs() * 4.8;
                self.idle_quirk_kind = (self.idle_quirk_kind + 1) % 3;
                self.idle_quirk_sec = 1.05;
                match self.idle_quirk_kind {
                    1 => {
                        // Playful elastic jiggle / antenna radar ping / wing flutter
                        self.squash.velocity += 3.0;
                        self.wing_flap = self.wing_flap.max(0.75);
                    }
                    2 => {
                        // Quick cheerful wink
                        self.wink_sec = self.wink_sec.max(0.55);
                    }
                    _ => {}
                }
            }
        }

        let quirk_tilt = if self.idle_quirk_sec > 0.0 && self.idle_quirk_kind == 0 {
            let phase = ((1.05 - self.idle_quirk_sec) / 1.05).clamp(0.0, 1.0);
            let dir = if (self.anim_time * 0.7).sin() >= 0.0 { 1.0 } else { -1.0 };
            (phase * std::f32::consts::PI).sin() * 0.14 * dir
        } else {
            0.0
        };
        let music_tilt = if ctx.is_playing && self.sleep_phase == SleepPhase::Awake {
            (self.anim_time * 3.5).sin() * (0.045 + ctx.audio_peak * 0.095)
        } else {
            0.0
        };
        let tgt_tilt = (self.eye_x * 0.14 + quirk_tilt + music_tilt).clamp(-0.24, 0.24);
        self.head_tilt_v += ((tgt_tilt - self.head_tilt) * 90.0 - self.head_tilt_v * 14.0) * dt;
        self.head_tilt = (self.head_tilt + self.head_tilt_v * dt).clamp(-0.26, 0.26);

        // Secondary antenna sway spring (driven by tilt + music peak)
        let ant_target = -self.head_tilt * 1.4
            + if ctx.is_playing {
                (self.anim_time * 7.5).sin() * (0.12 + ctx.audio_peak * 0.35)
            } else {
                0.0
            };
        self.antenna_vel += ((ant_target - self.antenna_angle) * 140.0 - self.antenna_vel * 10.5) * dt;
        self.antenna_angle = (self.antenna_angle + self.antenna_vel * dt).clamp(-0.75, 0.75);

        // Music beat impulse on squash/hop/wings
        if ctx.is_playing && ctx.audio_peak > 0.36 && self.sleep_phase == SleepPhase::Awake {
            let beat = (ctx.audio_peak - 0.36).clamp(0.0, 0.64);
            self.squash.velocity += beat * 12.0 * dt;
            self.wing_flap = self.wing_flap.max(beat * 0.9);
        }

        // Step organic squash & hop springs
        self.squash.step(0.0, dt, false);
        self.hop_y.step(0.0, dt, false);
        // Clamp hop so mascot never leaves its pod upward
        self.hop_y.value = self.hop_y.value.clamp(-9.0, 2.5);

        // Periodic contextual particle emissions (compact offsets & gentle velocities so particles
        // stay cleanly inside the Companion Pod aura and never leak stray 1px artifacts)
        let mood = self.current_mood(ctx);
        if mood == MascotMood::Music {
            self.music_note_timer -= dt;
            if self.music_note_timer <= 0.0 {
                self.music_note_timer = 1.6 - ctx.audio_peak * 0.4;
                let side = if (self.anim_time * 2.7).sin() >= 0.0 { 1.0 } else { -1.0 };
                self.spawn_particle(
                    ParticleKind::MusicNote,
                    Vec2::new(side * 8.5, -6.5),
                    Vec2::new(side * 2.4, -7.2),
                    1.05,
                    ctx.accent_rgb,
                    0.82,
                );
            }
        }
        if mood == MascotMood::Sleeping {
            self.sleep_z_timer -= dt;
            if self.sleep_z_timer <= 0.0 {
                self.sleep_z_timer = 1.4;
                self.spawn_particle(
                    ParticleKind::SleepZ,
                    Vec2::new(6.5, -6.0),
                    Vec2::new(3.2, -6.5),
                    1.25,
                    [176, 206, 255],
                    0.85,
                );
            }
        }
        if mood == MascotMood::Overheated {
            self.sweat_timer -= dt;
            if self.sweat_timer <= 0.0 {
                self.sweat_timer = 1.05;
                self.spawn_particle(
                    ParticleKind::SweatDrop,
                    Vec2::new(8.5, -5.0),
                    Vec2::new(1.8, 7.5),
                    0.8,
                    [110, 212, 255],
                    0.85,
                );
            }
        }

        // Advance active inline particles (strictly clamped within compact pod radius)
        for p in &mut self.particles {
            if !p.active {
                continue;
            }
            p.age += dt;
            if p.age >= p.lifetime {
                p.active = false;
                continue;
            }
            p.offset += p.vel * dt;
            // Gentle horizontal sine drift for floating particles
            if matches!(
                p.kind,
                ParticleKind::MusicNote | ParticleKind::Heart | ParticleKind::SleepZ
            ) {
                p.offset.x += (p.age * 4.8).sin() * 2.6 * dt;
            }
            p.offset.x = p.offset.x.clamp(-14.5, 14.5);
            p.offset.y = p.offset.y.clamp(-15.5, 12.5);
        }
    }
}

/// Renders the selected living companion skin cleanly centered at `center` with base `radius`.
/// Works identically at full Pod scale (`radius ~ 12.6..15`), Settings Gallery preview (`radius ~ 15.2..18`),
/// and Collapsed/Minimal pill miniature scale (`radius ~ 8.2..10`).
pub fn render_mascot(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    skin: MascotSkin,
    state: &MascotState,
    ctx: &MascotContext,
    show_particles: bool,
) {
    let mood = state.current_mood(ctx);
    let mini = radius < 11.5;

    // Breathing + beat bounce + elastic squash-and-stretch
    let breath = state.breath_phase.sin() * 0.030;
    let music_bob = if ctx.is_playing && mood != MascotMood::Sleeping {
        (state.anim_time * 7.0).sin().abs() * (0.35 + ctx.audio_peak * 1.9) * (radius / 15.0)
    } else {
        0.0
    };
    let (hover_float_x, hover_float_y) = if skin == MascotSkin::Lumi && mood != MascotMood::Sleeping {
        let scale = radius / 15.0;
        (
            (state.anim_time * 1.3).sin() * 0.72 * scale,
            (state.anim_time * 2.6).sin() * 1.40 * scale,
        )
    } else {
        (0.0, 0.0)
    };
    let elastic_mul = if skin == MascotSkin::Mochi { 1.35 } else { 1.0 };
    let sq = (state.squash.value * 0.13 * elastic_mul).clamp(-0.20, 0.22);
    let mut sx = 1.0 - sq + breath * 0.45;
    let mut sy = 1.0 + sq + breath;

    // Mochi melts slightly wider/flatter into a cozy puddle when sleeping
    if skin == MascotSkin::Mochi && mood == MascotMood::Sleeping {
        sx *= 1.16;
        sy *= 0.82;
    } else if mood == MascotMood::CatchingFile {
        sx *= 0.94;
        sy *= 1.07;
    }

    let hop_scaled = state.hop_y.value * (radius / 15.0);
    let body_c = Pos2::new(
        center.x + state.head_tilt * radius * 0.26 + hover_float_x,
        center.y + hop_scaled - music_bob + hover_float_y,
    );

    let r_x = radius * sx;
    let r_y = radius * sy;

    // Smooth borderless radial ambient halo behind character (zero hard circular sticker edge!)
    let halo_rgb = match mood {
        MascotMood::Focus => [244, 114, 78],
        MascotMood::Celebrating => [246, 202, 76],
        MascotMood::Purring => [251, 113, 148],
        MascotMood::Overheated => [244, 114, 78],
        MascotMood::Music => ctx.accent_rgb,
        _ => skin.signature_rgb(),
    };
    let halo_alpha = match skin {
        MascotSkin::Lumi => if mini { 42 } else { 62 },
        MascotSkin::Mochi => if mini { 34 } else { 50 },
        _ => if mini { 28 } else { 42 },
    };
    draw_soft_radial_halo(painter, body_c, radius * 1.24, halo_rgb, halo_alpha);

    match skin {
        MascotSkin::Kibo => draw_skin_kibo(painter, body_c, r_x, r_y, state, mood, ctx, mini),
        MascotSkin::Mochi => draw_skin_mochi(painter, body_c, r_x, r_y, state, mood, ctx, mini),
        MascotSkin::Lumi => draw_skin_lumi(painter, body_c, r_x, r_y, state, mood, ctx, mini),
        MascotSkin::Kuro => draw_skin_kuro(painter, body_c, r_x, r_y, state, mood, ctx, mini),
    }

    // Sleek headphones overlay when playing music (adapted cleanly per skin)
    if ctx.is_playing && mood != MascotMood::Sleeping && mood != MascotMood::Yawning {
        draw_headphones(painter, body_c, r_x, r_y, ctx.accent_rgb, skin, mini);
    }

    // Zero-alloc micro-particles floating cleanly inside pod aura (radial boundary fade -> zero stray 1px dots)
    if show_particles && !mini {
        let p_scale = (radius / 15.0).clamp(0.75, 1.30);
        let max_dist = radius * 1.32;
        for p in &state.particles {
            if !p.active {
                continue;
            }
            let t = (p.age / p.lifetime).clamp(0.0, 1.0);
            let alpha_f = if t < 0.2 {
                t / 0.2
            } else {
                (1.0 - t) / 0.8
            };
            let off = Vec2::new(p.offset.x * p_scale, p.offset.y * p_scale);
            let dist = off.length();
            if dist >= max_dist {
                continue;
            }
            let edge_fade = ((max_dist - dist) / (radius * 0.28)).clamp(0.0, 1.0);
            let alpha = (alpha_f.clamp(0.0, 1.0) * edge_fade * 225.0) as u8;
            if alpha < 12 {
                continue;
            }
            let pos = center + off;
            draw_particle(painter, pos, p.kind, p.color, alpha, p.scale * p_scale);
        }
    }
}

/// Smooth 2-ring borderless radial glow mesh (100% linear premultiplied alpha, zero hard disk edge).
fn draw_soft_radial_halo(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    rgb: [u8; 3],
    center_alpha: u8,
) {
    if radius <= 1.5 || center_alpha == 0 {
        return;
    }
    const SEGS: usize = 24;
    let col_c = premul_rgba(rgb[0], rgb[1], rgb[2], center_alpha);
    let col_m = premul_rgba(rgb[0], rgb[1], rgb[2], ((center_alpha as f32) * 0.42).round() as u8);
    let col_o = premul_rgba(rgb[0], rgb[1], rgb[2], 0);

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::ZERO,
        color: col_c,
    });
    for i in 0..SEGS {
        let a = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        let (ca, sa) = (a.cos(), a.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(center.x + ca * radius * 0.48, center.y + sa * radius * 0.48),
            uv: Pos2::ZERO,
            color: col_m,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(center.x + ca * radius, center.y + sa * radius),
            uv: Pos2::ZERO,
            color: col_o,
        });
    }
    for i in 0..SEGS {
        let next = (i + 1) % SEGS;
        let m0 = (1 + i * 2) as u32;
        let o0 = (2 + i * 2) as u32;
        let m1 = (1 + next * 2) as u32;
        let o1 = (2 + next * 2) as u32;
        mesh.indices.extend_from_slice(&[0, m0, m1]);
        mesh.indices.extend_from_slice(&[m0, o0, o1, m0, o1, m1]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Linearly interpolates two premultiplied `Color32` colors (preserves `r, g, b <= a`).
#[inline]
fn lerp_premul(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp_u8 = |u: u8, v: u8| -> u8 {
        (u as f32 + (v as f32 - u as f32) * t).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        lerp_u8(a.r(), b.r()),
        lerp_u8(a.g(), b.g()),
        lerp_u8(a.b(), b.b()),
        lerp_u8(a.a(), b.a()),
    )
}

/// Draws a smooth vertical linear gradient strictly inside a uniformly rounded rectangle
/// (exact circular corner arc sampling, zero corner bleed, 100% premultiplied alpha).
fn draw_rounded_rect_vgrad(
    painter: &Painter,
    rect: Rect,
    rounding: f32,
    top_col: Color32,
    bot_col: Color32,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let r = rounding.clamp(0.0, (w.min(h) * 0.5).max(0.0));
    const ARC_STEPS: usize = 5;
    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(ARC_STEPS * 2 + 2);

    // Top circular arc: theta from 0 (top edge) to PI/2 (corner tangent)
    for i in 0..=ARC_STEPS {
        let theta = (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
        let y = rect.top() + r * (1.0 - theta.cos());
        let dx = r * (1.0 - theta.sin());
        rows.push((y, dx));
    }
    // Bottom circular arc: theta from 0 (corner tangent) to PI/2 (bottom edge)
    for i in 0..=ARC_STEPS {
        let theta = (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
        let y = rect.bottom() - r + r * theta.sin();
        let dx = r * (1.0 - theta.cos());
        rows.push((y, dx));
    }

    let mut mesh = egui::epaint::Mesh::default();
    for &(y, dx) in &rows {
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        let col = lerp_premul(top_col, bot_col, t);
        let xl = (rect.left() + dx).min(rect.center().x);
        let xr = (rect.right() - dx).max(rect.center().x);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(xl, y),
            uv: Pos2::ZERO,
            color: col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(xr, y),
            uv: Pos2::ZERO,
            color: col,
        });
    }
    for i in 0..rows.len().saturating_sub(1) {
        let base = (i * 2) as u32;
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Delicate glowing cyan music note hovering cleanly at Kibo's top-right when music plays.
fn draw_kibo_music_note(painter: &Painter, pos: Pos2, s: f32, rgb: [u8; 3]) {
    let nr = (s * 0.14).max(1.3);
    draw_soft_radial_halo(painter, pos, nr * 3.1, rgb, 78);
    let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let sw = (s * 0.075).max(1.0);
    // Crisp beamed eighth-note pair matching the target mockup
    let n1 = Pos2::new(pos.x - nr * 0.95, pos.y + nr * 0.85);
    let n2 = Pos2::new(pos.x + nr * 0.72, pos.y + nr * 0.45);
    let t1 = Pos2::new(n1.x + nr * 0.42, n1.y - nr * 2.1);
    let t2 = Pos2::new(n2.x + nr * 0.42, n2.y - nr * 2.1);
    painter.circle_filled(n1, nr * 0.56, col);
    painter.circle_filled(n2, nr * 0.56, col);
    painter.line_segment([Pos2::new(n1.x + nr * 0.42, n1.y), t1], Stroke::new(sw, col));
    painter.line_segment([Pos2::new(n2.x + nr * 0.42, n2.y), t2], Stroke::new(sw, col));
    painter.line_segment([t1, t2], Stroke::new(sw * 1.25, col));
}

/// Skin 0 — **Kibo** (Cyber Visor Bot): glossy pale silver-white rounded-square robot head with
/// metallic bevel rim, deep navy curved glass visor screen, bright glowing cyan dot/pill eyes +
/// subtle happy curved smile, sleek mini shoulders, compact silver antenna with glowing cyan tip,
/// and delicate top-right cyan music note when playing music.
fn draw_skin_kibo(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    state: &MascotState,
    mood: MascotMood,
    ctx: &MascotContext,
    mini: bool,
) {
    let s = rx.min(ry);
    let head_c = if mini {
        Pos2::new(c.x, c.y + ry * 0.04)
    } else {
        Pos2::new(c.x, c.y - ry * 0.06)
    };
    let head_w = if mini { rx * 1.66 } else { rx * 1.54 };
    let head_h = if mini { ry * 1.38 } else { ry * 1.28 };
    let head_r = s * if mini { 0.44 } else { 0.42 };

    let orb_rgb = match mood {
        MascotMood::Focus => [244, 114, 78],
        MascotMood::Overheated => [252, 102, 88],
        MascotMood::Purring => [255, 134, 180],
        MascotMood::Celebrating => [252, 212, 86],
        MascotMood::Music => [72, 232, 255],
        _ => [72, 232, 255],
    };

    // 1. Compact silver-white top antenna with glowing cyan tip (fits cleanly inside 42x42 pod!)
    let ant_base = Pos2::new(head_c.x, head_c.y - head_h * 0.49);
    let ant_len = ry * if mini { 0.30 } else { 0.33 };
    let sway = (state.antenna_angle * 0.65).clamp(-0.42, 0.42);
    let tip = Pos2::new(
        ant_base.x + sway.sin() * ant_len,
        ant_base.y - sway.cos() * ant_len,
    );
    // Tiny metallic base socket on crown
    let sock = Rect::from_center_size(
        Pos2::new(ant_base.x, ant_base.y + ry * 0.01),
        Vec2::new((s * 0.24).max(2.0), (s * 0.10).max(1.1)),
    );
    painter.rect_filled(sock, Rounding::same(s * 0.05), Color32::from_rgb(174, 190, 214));
    // Clean slender silver-white antenna stem
    painter.line_segment(
        [ant_base, tip],
        Stroke::new((s * 0.095).max(1.1), Color32::from_rgb(206, 220, 238)),
    );
    let orb_r = (s * 0.135).max(1.4) * (1.0 + ctx.audio_peak * 0.18);
    if !mini && state.idle_quirk_sec > 0.0 && state.idle_quirk_kind == 1 {
        let p = ((1.05 - state.idle_quirk_sec) / 1.05).clamp(0.0, 1.0);
        let ring_r = orb_r * (1.2 + p * 2.8);
        let ring_a = ((1.0 - p) * 165.0).round() as u8;
        painter.circle_stroke(tip, ring_r, Stroke::new(1.0, premul_rgba(orb_rgb[0], orb_rgb[1], orb_rgb[2], ring_a)));
    }
    draw_soft_radial_halo(painter, tip, orb_r * 2.7, orb_rgb, 115);
    painter.circle_filled(tip, orb_r, Color32::from_rgb(orb_rgb[0], orb_rgb[1], orb_rgb[2]));
    painter.circle_filled(
        Pos2::new(tip.x - orb_r * 0.26, tip.y - orb_r * 0.26),
        (orb_r * 0.42).max(0.7),
        premul_rgba(255, 255, 255, 235),
    );

    // 2. Cute compact silver-white mini torso/shoulders peeking cleanly underneath head (when !mini)
    if !mini {
        let neck = Rect::from_center_size(
            Pos2::new(head_c.x, head_c.y + head_h * 0.52),
            Vec2::new(rx * 0.56, ry * 0.16),
        );
        painter.rect_filled(neck, Rounding::same(s * 0.06), Color32::from_rgb(38, 49, 72));

        let torso = Rect::from_center_size(
            Pos2::new(head_c.x, head_c.y + head_h * 0.72),
            Vec2::new(rx * 0.94, ry * 0.36),
        );
        let t_r = s * 0.16;
        draw_rounded_rect_vgrad(
            painter,
            torso,
            t_r,
            Color32::from_rgb(220, 231, 246),
            Color32::from_rgb(138, 154, 180),
        );
        painter.rect_stroke(
            torso,
            Rounding::same(t_r),
            Stroke::new(0.75, premul_rgba(244, 250, 255, 130)),
        );
        // Subtle dark chest detail + tiny cyan core light
        let chest_bar = Rect::from_center_size(
            Pos2::new(torso.center().x, torso.center().y + ry * 0.02),
            Vec2::new(rx * 0.34, (ry * 0.11).max(1.4)),
        );
        painter.rect_filled(chest_bar, Rounding::same(s * 0.05), Color32::from_rgb(28, 38, 58));
        painter.circle_filled(
            chest_bar.center(),
            (s * 0.055).max(0.75),
            Color32::from_rgb(orb_rgb[0], orb_rgb[1], orb_rgb[2]),
        );
    }

    // 3. Flush silver-white side ear-caps when headphones are NOT active
    let wearing_phones =
        ctx.is_playing && mood != MascotMood::Sleeping && mood != MascotMood::Yawning;
    if !wearing_phones {
        let cap_w = (rx * 0.17).max(1.8);
        let cap_h = head_h * 0.44;
        for sign in [-1.0_f32, 1.0_f32] {
            let cap = Rect::from_center_size(
                Pos2::new(head_c.x + sign * head_w * 0.51, head_c.y + head_h * 0.02),
                Vec2::new(cap_w, cap_h),
            );
            draw_rounded_rect_vgrad(
                painter,
                cap,
                cap_w * 0.45,
                Color32::from_rgb(224, 234, 248),
                Color32::from_rgb(142, 158, 184),
            );
            painter.rect_stroke(
                cap,
                Rounding::same(cap_w * 0.45),
                Stroke::new(0.7, premul_rgba(255, 255, 255, 130)),
            );
        }
    }

    // 4. Glossy pale silver-white rounded-square robot head with metallic bevel rim
    let chassis = Rect::from_center_size(head_c, Vec2::new(head_w, head_h));
    // Subtle lower drop shadow on neck
    draw_rounded_rect_vgrad(
        painter,
        chassis,
        head_r,
        Color32::from_rgb(238, 245, 254), // luminous pearl-silver top
        Color32::from_rgb(154, 170, 196), // cool metallic lower bevel
    );
    // Glossy top-crown sheen inside head silhouette
    let crown_rect = Rect::from_min_max(
        Pos2::new(chassis.left() + s * 0.14, chassis.top() + s * 0.06),
        Pos2::new(chassis.right() - s * 0.14, chassis.top() + head_h * 0.36),
    );
    draw_rounded_rect_vgrad(
        painter,
        crown_rect,
        head_r * 0.55,
        premul_rgba(255, 255, 255, 115),
        premul_rgba(255, 255, 255, 0),
    );
    // Crisp luminous metallic outer bevel rim
    painter.rect_stroke(
        chassis,
        Rounding::same(head_r),
        Stroke::new(0.95, premul_rgba(246, 251, 255, 175)),
    );

    // Subtle dark-metallic recessed bezel housing the visor
    let bezel = Rect::from_center_size(
        Pos2::new(head_c.x, head_c.y + head_h * 0.03),
        Vec2::new(head_w * 0.85, head_h * 0.74),
    );
    painter.rect_filled(
        bezel,
        Rounding::same(head_r * 0.72),
        Color32::from_rgb(54, 68, 94),
    );

    // 5. Deep navy curved glass visor screen
    let visor = bezel.shrink((s * 0.055).max(0.65));
    let v_r = head_r * 0.64;
    draw_rounded_rect_vgrad(
        painter,
        visor,
        v_r,
        Color32::from_rgb(17, 30, 56), // deep midnight navy top
        Color32::from_rgb(7, 13, 28),  // obsidian-navy bottom
    );
    // Soft ambient cyan glass luminescence inside visor
    draw_soft_radial_halo(painter, visor.center(), s * 0.54, orb_rgb, 36);
    // Delicate upper-left curved glass reflection highlight
    if !mini {
        let gloss = Rect::from_min_max(
            Pos2::new(visor.left() + s * 0.14, visor.top() + s * 0.07),
            Pos2::new(visor.right() - s * 0.24, visor.top() + visor.height() * 0.34),
        );
        draw_rounded_rect_vgrad(
            painter,
            gloss,
            v_r * 0.5,
            premul_rgba(220, 240, 255, 44),
            premul_rgba(220, 240, 255, 0),
        );
    }
    painter.rect_stroke(
        visor,
        Rounding::same(v_r),
        Stroke::new(0.75, premul_rgba(128, 214, 255, 76)),
    );

    // 6. Bright glowing cyan dot/pill eyes + subtle happy curved smile
    let led_rgb = match mood {
        MascotMood::Focus => [252, 138, 94],
        MascotMood::Purring => [255, 138, 182],
        MascotMood::Celebrating => [252, 214, 92],
        MascotMood::Overheated => [255, 114, 96],
        _ => [82, 236, 255],
    };
    let eye_off_x = state.eye_x * rx * 0.12;
    let eye_off_y = state.eye_y * ry * 0.09;
    let eye_sep = visor.width() * 0.22;
    let eye_y = visor.center().y - visor.height() * 0.07 + eye_off_y;
    let le = Pos2::new(visor.center().x - eye_sep + eye_off_x, eye_y);
    let re = Pos2::new(visor.center().x + eye_sep + eye_off_x, eye_y);

    draw_kibo_visor_face(painter, le, re, visor, s, state, mood, led_rgb, mini);

    // 7. Delicate tiny floating cyan music note at top-right when playing music (matching target mockup!)
    if wearing_phones && !mini {
        let bob = (state.anim_time * 3.8).sin() * s * 0.065;
        let note_pos = Pos2::new(c.x + rx * 0.94, c.y - ry * 0.86 + bob);
        draw_kibo_music_note(painter, note_pos, s, [76, 232, 255]);
    }
}

/// Smooth 5-point curved happy arc (`^ ^`) replacing angular 3-point triangles.
fn draw_happy_arc(painter: &Painter, center: Pos2, half_w: f32, arch_h: f32, stroke: Stroke) {
    let pts = vec![
        Pos2::new(center.x - half_w, center.y + arch_h * 0.35),
        Pos2::new(center.x - half_w * 0.52, center.y - arch_h * 0.42),
        Pos2::new(center.x, center.y - arch_h * 0.72),
        Pos2::new(center.x + half_w * 0.52, center.y - arch_h * 0.42),
        Pos2::new(center.x + half_w, center.y + arch_h * 0.35),
    ];
    painter.add(Shape::line(pts, stroke));
}

/// Crisp 4-point luminous sparkle star eye for Celebration mood.
fn draw_star_eye(painter: &Painter, c: Pos2, r: f32, outer: Color32, core: Color32) {
    let inner = r * 0.36;
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + inner, c.y - inner),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x + inner, c.y + inner),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - inner, c.y + inner),
        Pos2::new(c.x - r, c.y),
        Pos2::new(c.x - inner, c.y - inner),
    ];
    painter.add(Shape::convex_polygon(
        vec![pts[0], pts[1], pts[2], pts[3], pts[4], pts[5], pts[6], pts[7]],
        outer,
        Stroke::NONE,
    ));
    painter.circle_filled(c, (r * 0.38).max(0.8), core);
}

/// Crisp glowing cyan dot/pill eyes + subtle happy curved smile inside Kibo's dark navy visor.
#[allow(clippy::too_many_arguments)]
fn draw_kibo_visor_face(
    painter: &Painter,
    le: Pos2,
    re: Pos2,
    visor: Rect,
    s: f32,
    state: &MascotState,
    mood: MascotMood,
    rgb: [u8; 3],
    mini: bool,
) {
    let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let core = Color32::from_rgb(
        rgb[0].saturating_add(130),
        rgb[1].saturating_add(45),
        255,
    );
    let sw = (s * 0.11).max(1.25);
    let er = (s * 0.135).max(1.45);
    let smile_c = Pos2::new(
        (le.x + re.x) * 0.5,
        (le.y + visor.bottom()) * 0.5 - s * 0.02,
    );

    let draw_smile = |curve_depth: f32, width_mul: f32| {
        if mini {
            return;
        }
        let hw = s * 0.18 * width_mul;
        let pts = vec![
            Pos2::new(smile_c.x - hw, smile_c.y - curve_depth * 0.35),
            Pos2::new(smile_c.x - hw * 0.45, smile_c.y + curve_depth * 0.45),
            Pos2::new(smile_c.x, smile_c.y + curve_depth * 0.68),
            Pos2::new(smile_c.x + hw * 0.45, smile_c.y + curve_depth * 0.45),
            Pos2::new(smile_c.x + hw, smile_c.y - curve_depth * 0.35),
        ];
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new((s * 0.15).max(1.8), premul_rgba(rgb[0], rgb[1], rgb[2], 65)),
        ));
        painter.add(Shape::line(pts, Stroke::new((s * 0.075).max(0.95), col)));
    };

    match mood {
        MascotMood::Sleeping => {
            for p in [le, re] {
                painter.line_segment(
                    [Pos2::new(p.x - er, p.y), Pos2::new(p.x + er, p.y)],
                    Stroke::new(sw, col),
                );
            }
        }
        MascotMood::Yawning => {
            for p in [le, re] {
                painter.line_segment(
                    [Pos2::new(p.x - er * 0.85, p.y), Pos2::new(p.x + er * 0.85, p.y)],
                    Stroke::new(sw, col),
                );
            }
            painter.circle_stroke(smile_c, (s * 0.11).max(1.3), Stroke::new(sw * 0.85, col));
        }
        MascotMood::Celebrating => {
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, er * 2.4, rgb, 95);
                draw_star_eye(painter, p, (er * 1.25).max(1.8), col, core);
            }
            if !mini {
                for bx in [le.x - er * 1.15, re.x + er * 1.15] {
                    painter.circle_filled(Pos2::new(bx, le.y + er * 1.05), (er * 0.55).max(0.9), premul_rgba(255, 138, 182, 110));
                }
            }
            draw_smile(s * 0.11, 1.2);
        }
        MascotMood::Happy | MascotMood::Purring => {
            for (idx, p) in [le, re].iter().enumerate() {
                draw_soft_radial_halo(painter, *p, er * 2.1, rgb, 75);
                if idx == 1 && state.wink_sec > 0.0 && mood == MascotMood::Happy {
                    painter.line_segment(
                        [Pos2::new(p.x - er * 0.9, p.y), Pos2::new(p.x + er * 0.9, p.y)],
                        Stroke::new(sw, col),
                    );
                } else {
                    draw_happy_arc(painter, *p, er * 0.98, er * 0.78, Stroke::new(sw, col));
                }
            }
            if !mini {
                let blush_a = if mood == MascotMood::Purring { 125 } else { 88 };
                for bx in [le.x - er * 1.15, re.x + er * 1.15] {
                    painter.circle_filled(Pos2::new(bx, le.y + er * 1.05), (er * 0.55).max(0.9), premul_rgba(255, 128, 174, blush_a));
                }
            }
            draw_smile(s * 0.10, 1.15);
        }
        MascotMood::Dizzy => {
            let spin = state.anim_time * 9.0;
            for p in [le, re] {
                painter.circle_stroke(p, er * 1.1, Stroke::new(sw * 0.85, col));
                let dot = Pos2::new(p.x + spin.cos() * er * 0.45, p.y + spin.sin() * er * 0.45);
                painter.circle_filled(dot, (er * 0.36).max(0.85), core);
            }
        }
        MascotMood::Startled | MascotMood::CatchingFile => {
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, er * 2.3, rgb, 90);
                painter.circle_stroke(p, er * 1.15, Stroke::new(sw, col));
            }
        }
        MascotMood::Focus => {
            painter.line_segment(
                [Pos2::new(le.x - er, le.y - er * 0.35), Pos2::new(le.x + er, le.y + er * 0.18)],
                Stroke::new(sw * 1.1, col),
            );
            painter.line_segment(
                [Pos2::new(re.x + er, re.y - er * 0.35), Pos2::new(re.x - er, re.y + er * 0.18)],
                Stroke::new(sw * 1.1, col),
            );
        }
        MascotMood::Overheated => {
            painter.line_segment(
                [Pos2::new(le.x - er, le.y + er * 0.15), Pos2::new(le.x + er * 0.85, le.y - er * 0.35)],
                Stroke::new(sw, col),
            );
            painter.line_segment(
                [Pos2::new(re.x + er, re.y + er * 0.15), Pos2::new(re.x - er * 0.85, re.y - er * 0.35)],
                Stroke::new(sw, col),
            );
        }
        _ => {
            let blink = (1.0 - (state.blink_progress * std::f32::consts::PI).sin()).clamp(0.14, 1.0);
            let ew = (s * 0.21).max(1.9);
            let eh = ((s * 0.24).max(2.1) * blink).max(1.3);
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, ew * 1.45, rgb, 95);
                let eye_rect = Rect::from_center_size(p, Vec2::new(ew, eh));
                painter.rect_filled(eye_rect, Rounding::same(ew * 0.5), col);
                if blink > 0.45 {
                    let inner = Rect::from_center_size(
                        Pos2::new(p.x - ew * 0.06, p.y - eh * 0.08),
                        Vec2::new(ew * 0.56, eh * 0.56),
                    );
                    painter.rect_filled(inner, Rounding::same(ew * 0.3), core);
                    if !mini {
                        painter.circle_filled(
                            Pos2::new(p.x - ew * 0.18, p.y - eh * 0.20),
                            (ew * 0.16).max(0.6),
                            Color32::WHITE,
                        );
                        painter.circle_filled(
                            Pos2::new(p.x + ew * 0.18, p.y + eh * 0.18),
                            (ew * 0.10).max(0.45),
                            premul_rgba(255, 255, 255, 180),
                        );
                    }
                }
            }
            draw_smile(s * 0.075, 0.95);
        }
    }
}

/// Skin 1 — **Mochi** (Liquid Jelly Blob): soft asymmetric translucent aqua-to-mint droplet
/// leaning slightly upper-right, smooth volumetric radial highlight gradient, curved glossy
/// banana specular streak along upper-left curve, cute glossy dark eyes + rosy cheeks, zero dark outline.
fn draw_skin_mochi(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    state: &MascotState,
    mood: MascotMood,
    ctx: &MascotContext,
    mini: bool,
) {
    let s = rx.min(ry);
    const PTS: usize = 36;
    let jiggle = if ctx.is_playing {
        (state.anim_time * 8.5).sin() * (0.035 + ctx.audio_peak * 0.07)
    } else {
        (state.anim_time * 2.1).sin() * 0.014
    };

    // Smooth asymmetric water-droplet contour leaning gently toward upper-right (matching MOCHI concept sheet)
    let mut contour = Vec::with_capacity(PTS);
    let mut angles = Vec::with_capacity(PTS);
    for i in 0..PTS {
        let a = (i as f32 / PTS as f32) * std::f32::consts::TAU;
        let ca = a.cos();
        let sa = a.sin();
        let (x_local, y_local) = if sa < 0.0 {
            let t = -sa; // 0 at equator -> 1 at apex
            let taper = 1.0 - 0.38 * t.powf(1.55);
            let lean = 0.30 * t.powf(1.42);
            let x = ca * rx * 0.96 * taper * (1.0 + jiggle * sa) + rx * lean;
            let y = sa * ry * 0.96 + ry * 0.06;
            (x, y)
        } else {
            // Plump resting jelly base
            let belly = 1.0 + 0.04 * (sa * std::f32::consts::PI).sin();
            let x = ca * rx * 0.96 * belly * (1.0 + jiggle * sa);
            let y = sa * ry * 0.82 + ry * 0.06;
            (x, y)
        };
        contour.push(Pos2::new(c.x + x_local, c.y + y_local));
        angles.push(a);
    }

    // 2-ring smooth radial volumetric jelly gradient (zero harsh dark outline!)
    let (core_col, mid_col) = if mood == MascotMood::Overheated {
        (
            premul_rgba(255, 224, 206, 244),
            premul_rgba(252, 162, 146, 232),
        )
    } else {
        (
            premul_rgba(216, 255, 244, 245), // luminous mint-ice interior glow
            premul_rgba(130, 238, 220, 232), // fresh translucent seafoam-mint
        )
    };
    let core_pos = Pos2::new(c.x - rx * 0.05, c.y - ry * 0.14);

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: core_pos,
        uv: Pos2::ZERO,
        color: core_col,
    });
    for (i, &pt) in contour.iter().enumerate() {
        let a = angles[i];
        let ca = a.cos();
        let sa = a.sin();
        let mid_pt = Pos2::new(
            core_pos.x + (pt.x - core_pos.x) * 0.58,
            core_pos.y + (pt.y - core_pos.y) * 0.58,
        );
        let outer_col = if mood == MascotMood::Overheated {
            premul_rgba(232, 114, 108, 224)
        } else if sa > 0.35 && ca > -0.25 {
            // Subsurface-scattered bright mint-aqua rim bounce along lower-right jelly base
            premul_rgba(136, 246, 238, 232)
        } else if sa > 0.15 {
            // Cool deeper aqua along lower-left shadow curve
            premul_rgba(72, 184, 228, 226)
        } else {
            // Translucent turquoise-aqua upper silhouette
            premul_rgba(86, 212, 236, 228)
        };
        mesh.vertices.push(egui::epaint::Vertex {
            pos: mid_pt,
            uv: Pos2::ZERO,
            color: mid_col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pt,
            uv: Pos2::ZERO,
            color: outer_col,
        });
    }
    let n = contour.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        let m0 = 1 + i * 2;
        let o0 = 2 + i * 2;
        let m1 = 1 + next * 2;
        let o1 = 2 + next * 2;
        mesh.indices.extend_from_slice(&[0, m0, m1]);
        mesh.indices.extend_from_slice(&[m0, o0, o1, m0, o1, m1]);
    }
    painter.add(Shape::mesh(mesh));

    // Whisper-soft translucent aqua outer sheen (never a harsh dark outline!)
    let mut rim = contour;
    if let Some(&first) = rim.first() {
        rim.push(first);
    }
    painter.add(Shape::line(rim, Stroke::new(0.75, premul_rgba(218, 255, 252, 74))));

    // Curved glossy tapered "banana" specular streak along upper-left jelly curve
    let mut ban_mesh = egui::epaint::Mesh::default();
    const BAN_STEPS: usize = 8;
    let ban_col = premul_rgba(255, 255, 255, 218);
    let ban_tip = premul_rgba(255, 255, 255, 130);
    for i in 0..=BAN_STEPS {
        let t = i as f32 / BAN_STEPS as f32;
        // Upper-left droplet shoulder curve (~198 deg to ~262 deg)
        let ang = std::f32::consts::PI * (1.10 + t * 0.35);
        let ca = ang.cos();
        let sa = ang.sin();
        let tap = 1.0 - 0.30 * (-sa).powf(1.5);
        let lean = 0.24 * (-sa).powf(1.4);
        let cx_p = c.x + ca * rx * 0.67 * tap + rx * lean;
        let cy_p = c.y + sa * ry * 0.68 + ry * 0.05;
        let half_w = (t * std::f32::consts::PI).sin().powf(0.75) * (s * 0.085).max(0.85);
        // Outward normal roughly along (ca, sa)
        let col = if i == 0 || i == BAN_STEPS { ban_tip } else { ban_col };
        ban_mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(cx_p + ca * half_w, cy_p + sa * half_w),
            uv: Pos2::ZERO,
            color: col,
        });
        ban_mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(cx_p - ca * half_w, cy_p - sa * half_w),
            uv: Pos2::ZERO,
            color: col,
        });
    }
    for i in 0..BAN_STEPS {
        let b = (i * 2) as u32;
        ban_mesh
            .indices
            .extend_from_slice(&[b, b + 1, b + 3, b, b + 3, b + 2]);
    }
    painter.add(Shape::mesh(ban_mesh));

    // Secondary specular water-droplet dot + subtle lower-right caustic gleam
    if !mini {
        painter.circle_filled(
            Pos2::new(c.x - rx * 0.64, c.y - ry * 0.04),
            (s * 0.058).max(0.75),
            premul_rgba(255, 255, 255, 175),
        );
        let mut caustic = Vec::with_capacity(6);
        for i in 0..=5 {
            let t = i as f32 / 5.0;
            let ang = std::f32::consts::PI * (0.12 + t * 0.26);
            caustic.push(Pos2::new(
                c.x + ang.cos() * rx * 0.68,
                c.y + ang.sin() * ry * 0.60 + ry * 0.06,
            ));
        }
        painter.add(Shape::line(
            caustic,
            Stroke::new((s * 0.08).max(1.0), premul_rgba(235, 255, 252, 130)),
        ));
    }

    // Cute glossy dark eyes + soft airbrushed rosy cheeks
    let eye_off_x = state.eye_x * rx * 0.14;
    let eye_off_y = state.eye_y * ry * 0.12;
    let eye_sep = rx * 0.30;
    let eye_y = c.y + ry * 0.07 + eye_off_y;
    let le = Pos2::new(c.x - eye_sep + eye_off_x, eye_y);
    let re = Pos2::new(c.x + eye_sep + eye_off_x, eye_y);

    // Layered soft airbrushed rosy cheeks
    let blush_hi = if matches!(mood, MascotMood::Purring | MascotMood::Happy | MascotMood::Celebrating) {
        135
    } else {
        86
    };
    for bx in [le.x - s * 0.15, re.x + s * 0.15] {
        let bc = Pos2::new(bx, eye_y + s * 0.19);
        painter.circle_filled(bc, (s * 0.18).max(1.4), premul_rgba(255, 126, 162, blush_hi / 2));
        painter.circle_filled(bc, (s * 0.11).max(1.0), premul_rgba(255, 114, 152, blush_hi));
    }

    // Keep Idle/Music ultra-clean matching concept sheet; show cute smile on Happy/Purring/Celebrating
    let show_mouth = matches!(
        mood,
        MascotMood::Happy | MascotMood::Purring | MascotMood::Celebrating | MascotMood::Yawning | MascotMood::Startled
    );
    draw_organic_eyes(
        painter,
        le,
        re,
        s * 1.04,
        state,
        mood,
        Color32::from_rgb(14, 38, 54),
        show_mouth,
        true,
    );
}

/// Skin 2 — **Lumi** (Lantern Spirit): completely borderless translucent lavender-to-indigo
/// gradient spirit with graceful 3-lobe ghostly hem, soft ambient radial halo, pure glowing
/// white/ice-blue oval eyes, and tiny floating stardust sparkles strictly within `1.25 * radius`.
fn draw_skin_lumi(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    state: &MascotState,
    mood: MascotMood,
    _ctx: &MascotContext,
    mini: bool,
) {
    let s = rx.min(ry);
    let max_mote_r = s * 1.18; // Strictly within 1.25 * radius!

    // 1. Tiny floating stardust sparkles strictly clamped within 1.18 * radius
    if !mini {
        const MOTES: [(f32, f32, f32, f32); 4] = [
            (-0.88, -0.58, 1.35, 0.0),
            (0.92, -0.66, 1.65, 1.7),
            (-0.98, 0.12, 1.15, 3.2),
            (0.96, 0.18, 1.45, 4.8),
        ];
        for &(bx, by, spd, off) in &MOTES {
            let ph = state.anim_time * spd + off;
            let mut dv = Vec2::new(
                bx * rx + ph.cos() * rx * 0.08,
                by * ry + (ph * 1.3).sin() * ry * 0.10,
            );
            let len = dv.length();
            if len > max_mote_r && len > 1e-4 {
                dv *= max_mote_r / len;
            }
            let mp = c + dv;
            let shimmer = 0.55 + 0.45 * ph.sin();
            let ma = (shimmer * 215.0).clamp(65.0, 225.0) as u8;
            let mr = (s * 0.068).max(0.85);
            painter.circle_filled(mp, mr * 2.1, premul_rgba(196, 186, 255, ma / 3));
            painter.circle_filled(mp, mr, premul_rgba(242, 240, 255, ma));
        }
    }

    // 2. Smooth domed head + flared 3-lobe scalloped ghostly hem (44 vertices)
    let mut contour: Vec<Pos2> = Vec::with_capacity(44);
    const DOME_SEGS: usize = 16;
    for i in 0..=DOME_SEGS {
        let t = i as f32 / DOME_SEGS as f32;
        let a = -t * std::f32::consts::PI; // 0 (right) -> -PI/2 (top) -> -PI (left)
        contour.push(Pos2::new(
            c.x + a.cos() * rx * 0.72,
            c.y - ry * 0.16 + a.sin() * ry * 0.76,
        ));
    }
    // Left flared drape edge down to left hem lobe
    for i in 1..=3 {
        let t = i as f32 / 3.0;
        let flare = t * t * rx * 0.20;
        contour.push(Pos2::new(
            c.x - rx * 0.72 - flare,
            c.y - ry * 0.16 + t * ry * 0.80,
        ));
    }
    // Graceful 3-lobe ghostly hem (left lobe -> valley -> plump center lobe -> valley -> right lobe)
    const HEM_SEGS: usize = 20;
    for i in 1..HEM_SEGS {
        let t = i as f32 / HEM_SEGS as f32;
        let half_w = rx * 0.92;
        let x = c.x - half_w + t * (half_w * 2.0);
        // 3 clear downward lobes at t=0, 0.5, 1.0 with gentle organic cloth float
        let three_lobe = (t * 2.0 * std::f32::consts::TAU).cos();
        let center_drop = (t * std::f32::consts::PI).sin() * ry * 0.13;
        let cloth_ripple = (t * std::f32::consts::TAU + state.hem_phase).sin() * ry * 0.045;
        let y = c.y + ry * 0.64 + center_drop + three_lobe * ry * 0.12 + cloth_ripple;
        contour.push(Pos2::new(x, y));
    }
    // Right flared drape edge back up to dome equator
    for i in (1..=3).rev() {
        let t = i as f32 / 3.0;
        let flare = t * t * rx * 0.20;
        contour.push(Pos2::new(
            c.x + rx * 0.72 + flare,
            c.y - ry * 0.16 + t * ry * 0.80,
        ));
    }

    // 3. Borderless 2-ring lavender-to-indigo translucent mesh (ZERO dark or white border stroke!)
    let core_pos = Pos2::new(c.x - rx * 0.04, c.y - ry * 0.24);
    let (core_col, mid_col) = if mood == MascotMood::Focus {
        (
            premul_rgba(244, 218, 255, 246),
            premul_rgba(186, 134, 252, 232),
        )
    } else {
        (
            premul_rgba(232, 224, 255, 246), // luminous pearl-lavender crown glow
            premul_rgba(166, 152, 255, 230), // vibrant spirit lavender
        )
    };
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: core_pos,
        uv: Pos2::ZERO,
        color: core_col,
    });
    for &pt in &contour {
        let mid_pt = Pos2::new(
            core_pos.x + (pt.x - core_pos.x) * 0.56,
            core_pos.y + (pt.y - core_pos.y) * 0.56,
        );
        let y_t = ((pt.y - (c.y - ry * 0.92)) / (ry * 1.80)).clamp(0.0, 1.0);
        let edge_col = if mood == MascotMood::Focus {
            let a = (224.0 - y_t * 76.0).clamp(138.0, 228.0) as u8;
            premul_rgba(154, 108, 240, a)
        } else {
            // Smooth lavender crown -> translucent indigo-violet floating hem
            let r_ch = (166.0 - y_t * 50.0).round() as u8;
            let g_ch = (154.0 - y_t * 52.0).round() as u8;
            let b_ch = (255.0 - y_t * 16.0).round() as u8;
            let a_ch = (226.0 - y_t * 78.0).clamp(138.0, 226.0) as u8;
            premul_rgba(r_ch, g_ch, b_ch, a_ch)
        };
        mesh.vertices.push(egui::epaint::Vertex {
            pos: mid_pt,
            uv: Pos2::ZERO,
            color: mid_col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pt,
            uv: Pos2::ZERO,
            color: edge_col,
        });
    }
    let n = contour.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        let m0 = 1 + i * 2;
        let o0 = 2 + i * 2;
        let m1 = 1 + next * 2;
        let o1 = 2 + next * 2;
        mesh.indices.extend_from_slice(&[0, m0, m1]);
        mesh.indices.extend_from_slice(&[m0, o0, o1, m0, o1, m1]);
    }
    painter.add(Shape::mesh(mesh));

    // Soft ethereal top-left sheen (completely borderless)
    if !mini {
        let sheen_c = Pos2::new(c.x - rx * 0.26, c.y - ry * 0.48);
        painter.circle_filled(sheen_c, (s * 0.22).max(1.6), premul_rgba(255, 255, 255, 44));
        painter.circle_filled(sheen_c, (s * 0.11).max(1.0), premul_rgba(255, 255, 255, 86));
    }

    // 4. Pure glowing white / ice-blue vertical oval spirit eyes
    let eye_off_x = state.eye_x * rx * 0.13;
    let eye_off_y = state.eye_y * ry * 0.10;
    let eye_sep = rx * 0.26;
    let eye_y = c.y - ry * 0.08 + eye_off_y;
    let le = Pos2::new(c.x - eye_sep + eye_off_x, eye_y);
    let re = Pos2::new(c.x + eye_sep + eye_off_x, eye_y);
    draw_lumi_eyes(painter, le, re, s, state, mood);
}

/// Pure glowing white/ice-blue oval spirit eyes with soft radial ice-blue halo for Lumi.
fn draw_lumi_eyes(
    painter: &Painter,
    le: Pos2,
    re: Pos2,
    s: f32,
    state: &MascotState,
    mood: MascotMood,
) {
    let glow_rgb = [144, 212, 255];
    let ice_white = Color32::from_rgb(244, 251, 255);
    let sw = (s * 0.11).max(1.25);
    let ew = (s * 0.19).max(1.8);
    let eh = (s * 0.30).max(2.5);

    match mood {
        MascotMood::Sleeping => {
            for p in [le, re] {
                painter.line_segment(
                    [Pos2::new(p.x - ew * 0.75, p.y), Pos2::new(p.x + ew * 0.75, p.y)],
                    Stroke::new(sw, ice_white),
                );
            }
        }
        MascotMood::Yawning => {
            for p in [le, re] {
                painter.line_segment(
                    [Pos2::new(p.x - ew * 0.7, p.y), Pos2::new(p.x + ew * 0.7, p.y)],
                    Stroke::new(sw, ice_white),
                );
            }
            let mc = Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.26);
            painter.circle_stroke(mc, (s * 0.12).max(1.4), Stroke::new(sw * 0.85, ice_white));
        }
        MascotMood::Celebrating => {
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, ew * 2.1, glow_rgb, 115);
                draw_star_eye(painter, p, (ew * 1.15).max(1.9), premul_rgba(196, 236, 255, 240), Color32::WHITE);
            }
            for bx in [le.x - ew * 1.05, re.x + ew * 1.05] {
                painter.circle_filled(Pos2::new(bx, le.y + eh * 0.55), (ew * 0.52).max(0.9), premul_rgba(244, 152, 212, 95));
            }
        }
        MascotMood::Happy | MascotMood::Purring => {
            for (idx, p) in [le, re].iter().enumerate() {
                draw_soft_radial_halo(painter, *p, ew * 1.6, glow_rgb, 88);
                if idx == 1 && state.wink_sec > 0.0 && mood == MascotMood::Happy {
                    painter.line_segment(
                        [Pos2::new(p.x - ew * 0.75, p.y), Pos2::new(p.x + ew * 0.75, p.y)],
                        Stroke::new(sw, ice_white),
                    );
                } else {
                    draw_happy_arc(painter, *p, ew * 0.88, eh * 0.52, Stroke::new(sw, ice_white));
                }
            }
            let blush_a = if mood == MascotMood::Purring { 110 } else { 78 };
            for bx in [le.x - ew * 1.05, re.x + ew * 1.05] {
                painter.circle_filled(Pos2::new(bx, le.y + eh * 0.55), (ew * 0.52).max(0.9), premul_rgba(244, 152, 212, blush_a));
            }
        }
        MascotMood::Dizzy => {
            let spin = state.anim_time * 9.0;
            for p in [le, re] {
                painter.circle_stroke(p, (s * 0.16).max(1.7), Stroke::new(sw * 0.85, ice_white));
                let dot = Pos2::new(p.x + spin.cos() * s * 0.08, p.y + spin.sin() * s * 0.08);
                painter.circle_filled(dot, (s * 0.06).max(0.9), Color32::WHITE);
            }
        }
        MascotMood::Startled | MascotMood::CatchingFile => {
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, ew * 1.9, glow_rgb, 110);
                painter.circle_stroke(p, (s * 0.17).max(1.7), Stroke::new(sw, ice_white));
            }
        }
        MascotMood::Focus => {
            painter.line_segment(
                [Pos2::new(le.x - ew * 0.75, le.y - eh * 0.22), Pos2::new(le.x + ew * 0.75, le.y + eh * 0.12)],
                Stroke::new(sw * 1.1, ice_white),
            );
            painter.line_segment(
                [Pos2::new(re.x + ew * 0.75, re.y - eh * 0.22), Pos2::new(re.x - ew * 0.75, re.y + eh * 0.12)],
                Stroke::new(sw * 1.1, ice_white),
            );
        }
        MascotMood::Overheated => {
            painter.line_segment(
                [Pos2::new(le.x - ew * 0.75, le.y + eh * 0.10), Pos2::new(le.x + ew * 0.65, le.y - eh * 0.22)],
                Stroke::new(sw, ice_white),
            );
            painter.line_segment(
                [Pos2::new(re.x + ew * 0.75, re.y + eh * 0.10), Pos2::new(re.x - ew * 0.65, re.y - eh * 0.22)],
                Stroke::new(sw, ice_white),
            );
        }
        _ => {
            let blink = (1.0 - (state.blink_progress * std::f32::consts::PI).sin()).clamp(0.14, 1.0);
            let h = (eh * blink).max(1.4);
            for p in [le, re] {
                draw_soft_radial_halo(painter, p, ew * 1.85, glow_rgb, 120);
                let outer = Rect::from_center_size(p, Vec2::new(ew * 1.15, h * 1.12));
                painter.rect_filled(outer, Rounding::same(ew * 0.6), premul_rgba(196, 236, 255, 220));
                let core = Rect::from_center_size(p, Vec2::new(ew * 0.86, h * 0.86));
                painter.rect_filled(core, Rounding::same(ew * 0.45), Color32::WHITE);
            }
        }
    }
}

/// Skin 3 — **Kuro** (Origami Owl): crisp low-poly multi-faceted origami owl with deep shadowed
/// navy wings & belly, two-tone teal faceted brow & angular ear tufts, sharp bright angular white
/// polygonal facial eye-masks, expressive eyes, and two-tone warm amber diamond origami beak.
fn draw_skin_kuro(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    state: &MascotState,
    mood: MascotMood,
    ctx: &MascotContext,
    _mini: bool,
) {
    let s = rx.min(ry);
    let flap = (state.wing_flap * 0.42
        + if ctx.is_playing { ctx.audio_peak * 0.30 } else { 0.0 })
        .clamp(0.0, 0.65);
    let wing_lift = flap * ry * 0.26;
    let crease = Stroke::new(0.6, premul_rgba(176, 228, 252, 58));

    // 1. Multi-faceted origami wings (upper teal-slate shoulder + deep shadowed navy wingtip)
    let lw_top = Pos2::new(c.x - rx * 0.62, c.y + ry * 0.02);
    let lw_mid = Pos2::new(c.x - rx * (0.98 + flap * 0.12), c.y + ry * 0.26 - wing_lift);
    let lw_bot = Pos2::new(c.x - rx * 0.68, c.y + ry * 0.72);
    let lw_in = Pos2::new(c.x - rx * 0.56, c.y + ry * 0.42);
    painter.add(Shape::convex_polygon(
        vec![lw_top, lw_in, lw_mid],
        Color32::from_rgb(48, 98, 122),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![lw_mid, lw_in, lw_bot],
        Color32::from_rgb(20, 44, 68),
        Stroke::NONE,
    ));
    painter.add(Shape::line(vec![lw_top, lw_mid, lw_bot], crease));

    let rw_top = Pos2::new(c.x + rx * 0.62, c.y + ry * 0.02);
    let rw_mid = Pos2::new(c.x + rx * (0.98 + flap * 0.12), c.y + ry * 0.26 - wing_lift);
    let rw_bot = Pos2::new(c.x + rx * 0.68, c.y + ry * 0.72);
    let rw_in = Pos2::new(c.x + rx * 0.56, c.y + ry * 0.42);
    painter.add(Shape::convex_polygon(
        vec![rw_top, rw_mid, rw_in],
        Color32::from_rgb(38, 82, 106),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![rw_mid, rw_bot, rw_in],
        Color32::from_rgb(14, 32, 52),
        Stroke::NONE,
    ));
    painter.add(Shape::line(vec![rw_top, rw_mid, rw_bot], crease));

    // 2. Two-facet 3D folded angular ear tufts (strictly triangular origami folds!)
    let lt_tip = Pos2::new(c.x - rx * 0.88, c.y - ry * 0.94);
    let lt_in = Pos2::new(c.x - rx * 0.18, c.y - ry * 0.66);
    let lt_mid = Pos2::new(c.x - rx * 0.46, c.y - ry * 0.56);
    let lt_out = Pos2::new(c.x - rx * 0.72, c.y - ry * 0.34);
    painter.add(Shape::convex_polygon(
        vec![lt_tip, lt_in, lt_mid],
        Color32::from_rgb(76, 148, 168), // lit upper teal ridge
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![lt_tip, lt_mid, lt_out],
        Color32::from_rgb(34, 78, 102), // shaded lower fold
        Stroke::NONE,
    ));

    let rt_tip = Pos2::new(c.x + rx * 0.88, c.y - ry * 0.94);
    let rt_in = Pos2::new(c.x + rx * 0.18, c.y - ry * 0.66);
    let rt_mid = Pos2::new(c.x + rx * 0.46, c.y - ry * 0.56);
    let rt_out = Pos2::new(c.x + rx * 0.72, c.y - ry * 0.34);
    painter.add(Shape::convex_polygon(
        vec![rt_tip, rt_mid, rt_in],
        Color32::from_rgb(64, 130, 152),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![rt_tip, rt_out, rt_mid],
        Color32::from_rgb(26, 62, 84),
        Stroke::NONE,
    ));

    // 3. Base dark midnight-navy convex polygonal owl silhouette
    let body = vec![
        Pos2::new(c.x - rx * 0.48, c.y - ry * 0.68),
        Pos2::new(c.x + rx * 0.48, c.y - ry * 0.68),
        Pos2::new(c.x + rx * 0.80, c.y - ry * 0.24),
        Pos2::new(c.x + rx * 0.66, c.y + ry * 0.54),
        Pos2::new(c.x, c.y + ry * 0.78),
        Pos2::new(c.x - rx * 0.66, c.y + ry * 0.54),
        Pos2::new(c.x - rx * 0.80, c.y - ry * 0.24),
    ];
    painter.add(Shape::convex_polygon(
        body,
        Color32::from_rgb(16, 30, 50),
        Stroke::NONE,
    ));

    // 4. Multi-faceted chest & shadowed navy belly mosaic (authentic low-poly lighting!)
    let beak_bot = Pos2::new(c.x, c.y + ry * 0.22);
    let chest_l = Pos2::new(c.x - rx * 0.60, c.y + ry * 0.14);
    let chest_r = Pos2::new(c.x + rx * 0.60, c.y + ry * 0.14);
    let mid_c = Pos2::new(c.x, c.y + ry * 0.48);
    let low_l = Pos2::new(c.x - rx * 0.56, c.y + ry * 0.52);
    let low_r = Pos2::new(c.x + rx * 0.56, c.y + ry * 0.52);
    let foot_l = Pos2::new(c.x - rx * 0.30, c.y + ry * 0.88);
    let foot_r = Pos2::new(c.x + rx * 0.30, c.y + ry * 0.88);
    let tail_c = Pos2::new(c.x, c.y + ry * 0.78);

    // Upper teal chest facets (lit left, shaded right)
    painter.add(Shape::convex_polygon(
        vec![chest_l, beak_bot, mid_c],
        Color32::from_rgb(62, 128, 152),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![beak_bot, chest_r, mid_c],
        Color32::from_rgb(44, 98, 124),
        Stroke::NONE,
    ));
    // Mid-belly slate-indigo facets
    painter.add(Shape::convex_polygon(
        vec![chest_l, mid_c, low_l],
        Color32::from_rgb(38, 74, 102),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![chest_r, low_r, mid_c],
        Color32::from_rgb(26, 54, 80),
        Stroke::NONE,
    ));
    // Lower deep shadowed navy belly + twin origami tail/foot tips
    painter.add(Shape::convex_polygon(
        vec![low_l, mid_c, tail_c, foot_l],
        Color32::from_rgb(24, 44, 72),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![mid_c, low_r, foot_r, tail_c],
        Color32::from_rgb(16, 30, 52),
        Stroke::NONE,
    ));

    // 5. Faceted teal crown & brow V-chevron
    let crown_c = Pos2::new(c.x, c.y - ry * 0.70);
    let brow_tip = Pos2::new(c.x, c.y - ry * 0.14);
    let brow_l = Pos2::new(c.x - rx * 0.70, c.y - ry * 0.42);
    let brow_r = Pos2::new(c.x + rx * 0.70, c.y - ry * 0.42);
    painter.add(Shape::convex_polygon(
        vec![crown_c, lt_in, brow_l, brow_tip],
        Color32::from_rgb(56, 118, 142),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![crown_c, brow_tip, brow_r, rt_in],
        Color32::from_rgb(38, 86, 110),
        Stroke::NONE,
    ));
    // Deep center brow crease
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x - rx * 0.22, c.y - ry * 0.64),
            Pos2::new(c.x + rx * 0.22, c.y - ry * 0.64),
            brow_tip,
        ],
        Color32::from_rgb(24, 58, 82),
        Stroke::NONE,
    ));

    // 6. Sharp bright angular white polygonal facial eye-masks (2 folded facets per side!)
    let ml_top_out = Pos2::new(c.x - rx * 0.72, c.y - ry * 0.36);
    let ml_top_in = Pos2::new(c.x - rx * 0.05, c.y - ry * 0.14);
    let ml_bot_in = Pos2::new(c.x - rx * 0.08, c.y + ry * 0.12);
    let ml_bot_out = Pos2::new(c.x - rx * 0.56, c.y + ry * 0.14);
    let ml_cheek = Pos2::new(c.x - rx * 0.80, c.y - ry * 0.10);
    painter.add(Shape::convex_polygon(
        vec![ml_top_out, ml_top_in, ml_bot_in, ml_cheek],
        Color32::from_rgb(238, 246, 253), // crisp bright paper-white upper facet
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![ml_cheek, ml_bot_in, ml_bot_out],
        Color32::from_rgb(206, 224, 238), // folded lower cheek shade
        Stroke::NONE,
    ));

    let mr_top_out = Pos2::new(c.x + rx * 0.72, c.y - ry * 0.36);
    let mr_top_in = Pos2::new(c.x + rx * 0.05, c.y - ry * 0.14);
    let mr_bot_in = Pos2::new(c.x + rx * 0.08, c.y + ry * 0.12);
    let mr_bot_out = Pos2::new(c.x + rx * 0.56, c.y + ry * 0.14);
    let mr_cheek = Pos2::new(c.x + rx * 0.80, c.y - ry * 0.10);
    painter.add(Shape::convex_polygon(
        vec![mr_top_in, mr_top_out, mr_cheek, mr_bot_in],
        Color32::from_rgb(228, 240, 250),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![mr_bot_in, mr_cheek, mr_bot_out],
        Color32::from_rgb(194, 214, 232),
        Stroke::NONE,
    ));

    // Subtle crisp paper-fold rim on eye masks & ear tips
    painter.add(Shape::line(vec![lt_tip, lt_in, crown_c, rt_in, rt_tip], crease));

    // 7. Expressive dark obsidian owl eyes nested inside the white origami masks
    let eye_off_x = state.eye_x * rx * 0.10;
    let eye_off_y = state.eye_y * ry * 0.08;
    let eye_sep = rx * 0.33;
    let eye_y = c.y - ry * 0.09 + eye_off_y;
    let le = Pos2::new(c.x - eye_sep + eye_off_x, eye_y);
    let re = Pos2::new(c.x + eye_sep + eye_off_x, eye_y);
    draw_organic_eyes(
        painter,
        le,
        re,
        s * 1.02,
        state,
        mood,
        Color32::from_rgb(10, 18, 30),
        false,
        false,
    );

    // 8. Two-tone folded 3D warm amber diamond origami beak
    let bk_top = Pos2::new(c.x, c.y - ry * 0.12);
    let bk_l = Pos2::new(c.x - rx * 0.14, c.y + ry * 0.04);
    let bk_r = Pos2::new(c.x + rx * 0.14, c.y + ry * 0.04);
    let bk_bot = Pos2::new(c.x, c.y + ry * 0.24);
    painter.add(Shape::convex_polygon(
        vec![bk_top, bk_bot, bk_l],
        Color32::from_rgb(255, 184, 56), // lit warm amber-gold left facet
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![bk_top, bk_r, bk_bot],
        Color32::from_rgb(228, 130, 24), // shaded rich amber right facet
        Stroke::NONE,
    ));
}

/// Dark expressive eyes for Mochi (glossy oval) & Kuro (crisp owl round) with catchlights.
#[allow(clippy::too_many_arguments)]
fn draw_organic_eyes(
    painter: &Painter,
    le: Pos2,
    re: Pos2,
    s: f32,
    state: &MascotState,
    mood: MascotMood,
    ink: Color32,
    draw_mouth: bool,
    oval_jelly: bool,
) {
    let sw = (s * 0.11).max(1.2);
    let er = (s * 0.135).max(1.5);

    match mood {
        MascotMood::Sleeping => {
            for p in [le, re] {
                let pts = vec![
                    Pos2::new(p.x - er, p.y - er * 0.15),
                    Pos2::new(p.x, p.y + er * 0.45),
                    Pos2::new(p.x + er, p.y - er * 0.15),
                ];
                painter.add(Shape::line(pts, Stroke::new(sw, ink)));
            }
        }
        MascotMood::Yawning => {
            for p in [le, re] {
                painter.line_segment(
                    [Pos2::new(p.x - er, p.y), Pos2::new(p.x + er, p.y)],
                    Stroke::new(sw, ink),
                );
            }
            if draw_mouth {
                painter.circle_filled(
                    Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.22),
                    (s * 0.11).max(1.3),
                    ink,
                );
            }
        }
        MascotMood::Celebrating => {
            for p in [le, re] {
                painter.circle_filled(p, er * 1.12, ink);
                draw_star_eye(painter, p, (er * 0.82).max(1.2), Color32::from_rgb(255, 224, 120), Color32::WHITE);
            }
            if draw_mouth {
                let mc = Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.16);
                painter.add(Shape::line(
                    vec![
                        Pos2::new(mc.x - er * 0.65, mc.y - er * 0.08),
                        Pos2::new(mc.x, mc.y + er * 0.46),
                        Pos2::new(mc.x + er * 0.65, mc.y - er * 0.08),
                    ],
                    Stroke::new(sw * 0.85, ink),
                ));
            }
        }
        MascotMood::Happy | MascotMood::Purring => {
            for (idx, p) in [le, re].iter().enumerate() {
                if idx == 1 && state.wink_sec > 0.0 && mood == MascotMood::Happy {
                    painter.line_segment(
                        [Pos2::new(p.x - er, p.y), Pos2::new(p.x + er, p.y)],
                        Stroke::new(sw, ink),
                    );
                } else {
                    draw_happy_arc(painter, *p, er * 1.02, er * 0.78, Stroke::new(sw, ink));
                }
            }
            if draw_mouth {
                let mc = Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.16);
                painter.add(Shape::line(
                    vec![
                        Pos2::new(mc.x - er * 0.62, mc.y - er * 0.08),
                        Pos2::new(mc.x, mc.y + er * 0.42),
                        Pos2::new(mc.x + er * 0.62, mc.y - er * 0.08),
                    ],
                    Stroke::new(sw * 0.85, ink),
                ));
            }
        }
        MascotMood::Dizzy => {
            let spin = state.anim_time * 9.0;
            for p in [le, re] {
                painter.circle_stroke(p, er * 1.15, Stroke::new(sw * 0.85, ink));
                painter.circle_filled(
                    Pos2::new(p.x + spin.cos() * er * 0.45, p.y + spin.sin() * er * 0.45),
                    (er * 0.38).max(0.9),
                    ink,
                );
            }
        }
        MascotMood::Startled | MascotMood::CatchingFile => {
            for p in [le, re] {
                painter.circle_filled(p, er * 1.22, ink);
                painter.circle_filled(
                    Pos2::new(p.x - er * 0.34, p.y - er * 0.34),
                    (er * 0.40).max(0.8),
                    Color32::WHITE,
                );
            }
            if draw_mouth {
                painter.circle_stroke(
                    Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.22),
                    (s * 0.095).max(1.2),
                    Stroke::new(sw * 0.85, ink),
                );
            }
        }
        MascotMood::Focus => {
            for p in [le, re] {
                painter.circle_filled(p, er * 0.95, ink);
                painter.circle_filled(
                    Pos2::new(p.x - er * 0.30, p.y - er * 0.28),
                    (er * 0.30).max(0.7),
                    Color32::WHITE,
                );
            }
            painter.line_segment(
                [Pos2::new(le.x - er, le.y - er * 1.0), Pos2::new(le.x + er, le.y - er * 0.45)],
                Stroke::new(sw * 0.9, ink),
            );
            painter.line_segment(
                [Pos2::new(re.x + er, re.y - er * 1.0), Pos2::new(re.x - er, re.y - er * 0.45)],
                Stroke::new(sw * 0.9, ink),
            );
        }
        MascotMood::Overheated => {
            for p in [le, re] {
                painter.circle_filled(p, er * 0.85, ink);
            }
            painter.line_segment(
                [Pos2::new(le.x - er, le.y - er * 0.5), Pos2::new(le.x + er, le.y - er * 1.05)],
                Stroke::new(sw * 0.85, ink),
            );
            painter.line_segment(
                [Pos2::new(re.x + er, re.y - er * 0.5), Pos2::new(re.x - er, re.y - er * 1.05)],
                Stroke::new(sw * 0.85, ink),
            );
        }
        _ => {
            let blink = (1.0 - (state.blink_progress * std::f32::consts::PI).sin()).clamp(0.14, 1.0);
            for p in [le, re] {
                if blink < 0.35 {
                    painter.line_segment(
                        [Pos2::new(p.x - er, p.y), Pos2::new(p.x + er, p.y)],
                        Stroke::new(sw, ink),
                    );
                } else if oval_jelly {
                    // Glossy vertically-oval dark jelly-bean eyes for Mochi with dual catch-lights & aqua lower gleam
                    let r_eye = Rect::from_center_size(p, Vec2::new(er * 1.72, er * 2.18));
                    painter.rect_filled(r_eye, Rounding::same(er * 0.86), ink);
                    painter.circle_filled(
                        Pos2::new(p.x, p.y + er * 0.56),
                        (er * 0.34).max(0.65),
                        premul_rgba(124, 242, 224, 82),
                    );
                    painter.circle_filled(
                        Pos2::new(p.x - er * 0.28, p.y - er * 0.42),
                        (er * 0.38).max(0.75),
                        Color32::WHITE,
                    );
                    painter.circle_filled(
                        Pos2::new(p.x + er * 0.28, p.y + er * 0.28),
                        (er * 0.19).max(0.45),
                        premul_rgba(255, 255, 255, 210),
                    );
                } else {
                    // Crisp glossy obsidian owl eyes with dual catch-lights & luminous cyan-amber lower iris gleam
                    painter.circle_filled(p, er * 1.08, ink);
                    painter.circle_filled(
                        Pos2::new(p.x, p.y + er * 0.42),
                        (er * 0.38).max(0.7),
                        premul_rgba(116, 210, 248, 92),
                    );
                    painter.circle_filled(
                        Pos2::new(p.x - er * 0.32, p.y - er * 0.32),
                        (er * 0.38).max(0.8),
                        Color32::WHITE,
                    );
                    painter.circle_filled(
                        Pos2::new(p.x + er * 0.26, p.y + er * 0.24),
                        (er * 0.18).max(0.45),
                        premul_rgba(255, 255, 255, 200),
                    );
                }
            }
            if draw_mouth {
                let mc = Pos2::new((le.x + re.x) * 0.5, le.y + s * 0.18);
                painter.add(Shape::line(
                    vec![
                        Pos2::new(mc.x - er * 0.42, mc.y),
                        Pos2::new(mc.x, mc.y + er * 0.26),
                        Pos2::new(mc.x + er * 0.42, mc.y),
                    ],
                    Stroke::new(sw * 0.75, ink),
                ));
            }
        }
    }
}

/// Sleek vector headphones rendered cleanly over the companion when music is playing.
/// For Kibo, matches the target UI mockup: glossy silver-white arched band + silver-white ear cups
/// with bright glowing cyan ear-pad accents, compactly hugging the head so nothing clips outside 42x42.
fn draw_headphones(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    accent: [u8; 3],
    skin: MascotSkin,
    mini: bool,
) {
    let s = rx.min(ry);
    let head_cy = if skin == MascotSkin::Kibo && !mini {
        c.y - ry * 0.06
    } else {
        c.y
    };
    let (band_rx, band_ry, cup_cy) = match skin {
        MascotSkin::Kibo => (
            rx * if mini { 0.96 } else { 0.90 },
            ry * if mini { 0.78 } else { 0.73 },
            head_cy + ry * 0.02,
        ),
        MascotSkin::Mochi => (rx * 0.95, ry * 0.86, c.y + ry * 0.04),
        MascotSkin::Lumi => (rx * 0.86, ry * 0.84, c.y - ry * 0.04),
        MascotSkin::Kuro => (rx * 0.92, ry * 0.80, c.y - ry * 0.02),
    };

    let mut arc = Vec::with_capacity(13);
    for i in 0..=12 {
        let a = std::f32::consts::PI + (i as f32 / 12.0) * std::f32::consts::PI;
        arc.push(Pos2::new(c.x + a.cos() * band_rx, head_cy + a.sin() * band_ry));
    }

    let band_w = if mini { 1.4 } else { (s * 0.14).max(1.8) };
    let band_outer = match skin {
        MascotSkin::Kibo => Color32::from_rgb(232, 240, 252),
        MascotSkin::Kuro => Color32::from_rgb(176, 198, 224),
        _ => Color32::from_rgb(224, 234, 250),
    };
    let band_shade = premul_rgba(92, 108, 136, 155);
    painter.add(Shape::line(arc.clone(), Stroke::new(band_w + 0.8, band_shade)));
    painter.add(Shape::line(arc, Stroke::new(band_w, band_outer)));

    let cyan_accent = if skin == MascotSkin::Kibo {
        [68, 228, 255]
    } else {
        accent
    };
    let pad_col = Color32::from_rgb(cyan_accent[0], cyan_accent[1], cyan_accent[2]);
    let cup_w = (s * 0.22).max(2.0);
    let cup_h = (s * 0.48).max(4.0);

    for sign in [-1.0_f32, 1.0_f32] {
        let cup_cx = c.x + sign * band_rx;
        let cup = Rect::from_center_size(Pos2::new(cup_cx, cup_cy), Vec2::new(cup_w, cup_h));
        if skin == MascotSkin::Kibo {
            // Glowing cyan inner ear-pad cushion hugging head side
            let pad = Rect::from_center_size(
                Pos2::new(cup_cx - sign * cup_w * 0.34, cup_cy),
                Vec2::new(cup_w * 0.52, cup_h * 0.82),
            );
            painter.rect_filled(pad, Rounding::same(cup_w * 0.28), pad_col);
            // Glossy silver-white outer headphone shell
            draw_rounded_rect_vgrad(
                painter,
                cup,
                cup_w * 0.48,
                Color32::from_rgb(238, 245, 254),
                Color32::from_rgb(154, 170, 196),
            );
            // Thin glowing cyan accent strip on outer cup
            let strip = Rect::from_center_size(
                Pos2::new(cup_cx + sign * cup_w * 0.14, cup_cy),
                Vec2::new((cup_w * 0.24).max(0.8), cup_h * 0.52),
            );
            painter.rect_filled(strip, Rounding::same(cup_w * 0.12), pad_col);
            painter.rect_stroke(
                cup,
                Rounding::same(cup_w * 0.48),
                Stroke::new(0.7, premul_rgba(255, 255, 255, 160)),
            );
        } else {
            painter.rect_filled(cup, Rounding::same(cup_w * 0.48), pad_col);
            painter.rect_stroke(
                cup,
                Rounding::same(cup_w * 0.48),
                Stroke::new(0.7, premul_rgba(255, 255, 255, 130)),
            );
        }
    }
}

/// Crisp vector-drawn micro-particles (zero text glyph glitches, 100% linear premultiplied alpha).
fn draw_particle(
    painter: &Painter,
    pos: Pos2,
    kind: ParticleKind,
    rgb: [u8; 3],
    alpha: u8,
    scale: f32,
) {
    let col = premul_rgba(rgb[0], rgb[1], rgb[2], alpha);
    let r = 3.0 * scale;
    match kind {
        ParticleKind::MusicNote => {
            painter.circle_filled(Pos2::new(pos.x - r * 0.35, pos.y + r * 0.55), r * 0.46, col);
            painter.line_segment(
                [
                    Pos2::new(pos.x + r * 0.05, pos.y + r * 0.55),
                    Pos2::new(pos.x + r * 0.05, pos.y - r * 0.82),
                ],
                Stroke::new((1.25 * scale).max(0.9), col),
            );
            painter.line_segment(
                [
                    Pos2::new(pos.x + r * 0.05, pos.y - r * 0.82),
                    Pos2::new(pos.x + r * 0.80, pos.y - r * 0.52),
                ],
                Stroke::new((1.35 * scale).max(0.9), col),
            );
        }
        ParticleKind::Heart => {
            let hr = r * 0.46;
            painter.circle_filled(Pos2::new(pos.x - hr * 0.65, pos.y - hr * 0.2), hr, col);
            painter.circle_filled(Pos2::new(pos.x + hr * 0.65, pos.y - hr * 0.2), hr, col);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(pos.x - hr * 1.45, pos.y + hr * 0.05),
                    Pos2::new(pos.x + hr * 1.45, pos.y + hr * 0.05),
                    Pos2::new(pos.x, pos.y + hr * 1.72),
                ],
                col,
                Stroke::NONE,
            ));
        }
        ParticleKind::Sparkle => {
            painter.line_segment(
                [Pos2::new(pos.x - r, pos.y), Pos2::new(pos.x + r, pos.y)],
                Stroke::new((1.15 * scale).max(0.85), col),
            );
            painter.line_segment(
                [Pos2::new(pos.x, pos.y - r), Pos2::new(pos.x, pos.y + r)],
                Stroke::new((1.15 * scale).max(0.85), col),
            );
            painter.circle_filled(pos, (r * 0.30).max(0.75), premul_rgba(255, 255, 255, alpha));
        }
        ParticleKind::WaterDrop | ParticleKind::SweatDrop => {
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(pos.x, pos.y - r * 0.95),
                    Pos2::new(pos.x + r * 0.60, pos.y + r * 0.25),
                    Pos2::new(pos.x, pos.y + r * 0.82),
                    Pos2::new(pos.x - r * 0.60, pos.y + r * 0.25),
                ],
                col,
                Stroke::NONE,
            ));
        }
        ParticleKind::SleepZ => {
            let zr = r * 0.74;
            let pts = vec![
                Pos2::new(pos.x - zr, pos.y - zr),
                Pos2::new(pos.x + zr, pos.y - zr),
                Pos2::new(pos.x - zr, pos.y + zr),
                Pos2::new(pos.x + zr, pos.y + zr),
            ];
            painter.add(Shape::line(pts, Stroke::new((1.15 * scale).max(0.9), col)));
        }
        ParticleKind::Exclaim => {
            painter.line_segment(
                [Pos2::new(pos.x, pos.y - r * 1.0), Pos2::new(pos.x, pos.y + r * 0.22)],
                Stroke::new((1.5 * scale).max(1.0), col),
            );
            painter.circle_filled(Pos2::new(pos.x, pos.y + r * 0.82), (r * 0.34).max(0.8), col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_skins_cycle_and_have_distinct_metadata() {
        let mut names = Vec::new();
        let mut s = MascotSkin::Kibo;
        for i in 0..4 {
            assert_eq!(MascotSkin::from_u32(i), s);
            assert!(!names.contains(&s.name()));
            names.push(s.name());
            s = s.next();
        }
        assert_eq!(s, MascotSkin::Kibo);
        assert_eq!(names, vec!["Kibo", "Mochi", "Lumi", "Kuro"]);
    }

    #[test]
    fn global_eye_tracking_clamps_smoothly_to_unit_bounds() {
        let mut st = MascotState::default();
        let ctx = MascotContext {
            global_cursor: Some(Pos2::new(3200.0, -1800.0)),
            pod_center: Pos2::new(100.0, 50.0),
            ..Default::default()
        };
        for _ in 0..90 {
            st.tick(0.016, &ctx);
        }
        assert!(st.eye_x > 0.3 && st.eye_x <= 1.0);
        assert!(st.eye_y < -0.3 && st.eye_y >= -1.0);
        assert!(st.head_tilt.abs() <= 0.22);
    }

    #[test]
    fn idle_transitions_awake_yawn_sleep_and_startled_wakeup() {
        let mut st = MascotState::default();
        let idle_ctx = MascotContext {
            user_idle_sec: 190,
            ..Default::default()
        };
        st.tick(0.05, &idle_ctx);
        assert_eq!(st.sleep_phase, SleepPhase::Yawning);
        assert_eq!(st.current_mood(&idle_ctx), MascotMood::Yawning);

        // Advance past 2.2s yawn -> Sleeping
        for _ in 0..50 {
            st.tick(0.05, &idle_ctx);
        }
        assert_eq!(st.sleep_phase, SleepPhase::Sleeping);
        assert_eq!(st.current_mood(&idle_ctx), MascotMood::Sleeping);

        // User moves mouse/presses key -> user_idle_sec drops to 0 -> startled wake-up!
        let wake_ctx = MascotContext {
            user_idle_sec: 0,
            ..Default::default()
        };
        st.tick(0.016, &wake_ctx);
        assert_eq!(st.sleep_phase, SleepPhase::Awake);
        assert_eq!(st.current_mood(&wake_ctx), MascotMood::Startled);
        assert!(st.startled_sec > 0.5);
        assert!(st.particles.iter().any(|p| p.active && p.kind == ParticleKind::Exclaim));
    }

    #[test]
    fn petting_spawns_hearts_and_rapid_clicks_trigger_dizzy() {
        let mut st = MascotState::default();
        let ctx = MascotContext::default();
        for i in 0..8 {
            let x = 50.0 + if i % 2 == 0 { 0.0 } else { 14.0 };
            st.on_hover_move(Pos2::new(x, 50.0));
        }
        assert!(st.purr_sec > 0.0);
        assert_eq!(st.current_mood(&ctx), MascotMood::Purring);
        assert!(st.particles.iter().any(|p| p.active && p.kind == ParticleKind::Heart));

        // 3 rapid clicks within 1.2s -> Dizzy
        st.on_click();
        st.on_click();
        st.on_click();
        assert!(st.dizzy_sec > 1.5);
        assert_eq!(st.current_mood(&ctx), MascotMood::Dizzy);
    }

    #[test]
    fn particle_pool_never_exceeds_eight_slots() {
        let mut st = MascotState::default();
        for i in 0..24 {
            st.spawn_particle(
                ParticleKind::Sparkle,
                Vec2::new(i as f32, 0.0),
                Vec2::new(0.0, -10.0),
                1.0,
                [255, 255, 255],
                1.0,
            );
        }
        assert_eq!(st.particles.len(), PARTICLE_POOL_SIZE);
        assert_eq!(st.active_particle_count(), PARTICLE_POOL_SIZE);
    }

    #[test]
    fn premul_rgba_and_particle_bounds_stay_clean() {
        for &a in &[0u8, 1, 17, 64, 128, 215, 255] {
            let c = premul_rgba(255, 180, 72, a);
            assert!(c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a());
        }
        let mut st = MascotState::default();
        let ctx = MascotContext {
            is_playing: true,
            audio_peak: 0.7,
            ..Default::default()
        };
        st.on_focus_complete();
        for _ in 0..40 {
            st.tick(0.02, &ctx);
            for p in &st.particles {
                if p.active {
                    assert!(p.offset.x.abs() <= 14.5 + 1e-3);
                    assert!(p.offset.y >= -15.5 - 1e-3 && p.offset.y <= 12.5 + 1e-3);
                }
            }
        }
    }

    #[test]
    fn preview_gaze_from_tracks_each_card_center_independently() {
        let st = MascotState::default();
        let cursor = Some(Pos2::new(200.0, 120.0));
        let left_card = st.preview_gaze_from(Pos2::new(80.0, 120.0), cursor);
        let right_card = st.preview_gaze_from(Pos2::new(320.0, 120.0), cursor);
        assert!(left_card.eye_x > 0.4, "left mascot should look right toward cursor");
        assert!(right_card.eye_x < -0.4, "right mascot should look left toward cursor");
        assert!(left_card.head_tilt > 0.0 && right_card.head_tilt < 0.0);
    }

    #[test]
    fn idle_quirk_triggers_and_decays_cleanly() {
        let mut st = MascotState::default();
        let ctx = MascotContext::default();
        let mut saw_quirk = false;
        for _ in 0..140 {
            st.tick(0.05, &ctx);
            if st.idle_quirk_sec > 0.0 {
                saw_quirk = true;
                assert!(st.needs_high_fps(false));
            }
            assert!(st.head_tilt.abs() <= 0.261);
        }
        assert!(saw_quirk, "spontaneous idle micro-behavior should trigger while awake & active");
    }
}
