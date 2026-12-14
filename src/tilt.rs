//! How a tablet is tilted, from its accelerometer. Whatever way it is held for a while counts as
//! straight ahead, so it works in the lap, on a table and in bed.
#![cfg_attr(not(windows), allow(dead_code))]

/// Tilting by about this much (the sine of the angle) is as far as the picture goes.
const FULL_TILT: f32 = 0.3;
/// How long a new way of holding the device takes to become the normal one, in seconds.
const SETTLE_SECONDS: f32 = 4.0;

#[derive(Default)]
pub struct Tilt {
    /// Looked for once; most computers have none.
    #[cfg(windows)]
    sensor: Option<Option<windows::Devices::Sensors::Accelerometer>>,
    rest: Option<[f32; 2]>,
}

/// Sideways and forward lean from gravity along the screen's x (right), y (up) and z (out) axes.
fn lean([x, y, z]: [f32; 3]) -> [f32; 2] {
    [x.clamp(-1.0, 1.0), z.atan2(y.hypot(0.2)).sin()]
}

#[cfg(windows)]
impl Tilt {
    fn sensor(&mut self) -> Option<&windows::Devices::Sensors::Accelerometer> {
        self.sensor
            .get_or_insert_with(|| windows::Devices::Sensors::Accelerometer::GetDefault().ok())
            .as_ref()
    }

    pub fn available(&mut self) -> bool {
        self.sensor().is_some()
    }

    /// The tilt away from the usual way of holding the device, or `None` without a sensor.
    pub fn read(&mut self, seconds: f32) -> Option<egui::Vec2> {
        let reading = self.sensor()?.GetCurrentReading().ok()?;
        let x = reading.AccelerationX().ok()? as f32;
        let y = reading.AccelerationY().ok()? as f32;
        let z = reading.AccelerationZ().ok()? as f32;
        let [x, y] = turned([x, y], quarter_turns());
        Some(self.away_from_rest(lean([x, y, z]), seconds))
    }
}

#[cfg(not(windows))]
impl Tilt {
    pub fn available(&mut self) -> bool {
        false
    }

    pub fn read(&mut self, _seconds: f32) -> Option<egui::Vec2> {
        None
    }
}

impl Tilt {
    fn away_from_rest(&mut self, lean: [f32; 2], seconds: f32) -> egui::Vec2 {
        let rest = self.rest.get_or_insert(lean);
        let settle = 1.0 - (-seconds / SETTLE_SECONDS).exp();
        for (rest, lean) in rest.iter_mut().zip(lean) {
            *rest += (lean - *rest) * settle;
        }
        egui::vec2(lean[0] - rest[0], lean[1] - rest[1]) / FULL_TILT
    }
}

/// The sensor is fixed to the device; the picture turns with how it is held.
fn turned([x, y]: [f32; 2], quarter_turns: u32) -> [f32; 2] {
    match quarter_turns % 4 {
        1 => [-y, x],
        2 => [-x, -y],
        3 => [y, -x],
        _ => [x, y],
    }
}

#[cfg(windows)]
fn quarter_turns() -> u32 {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe {
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
            mode.Anonymous1.Anonymous2.dmDisplayOrientation.0
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_still_comes_back_to_the_middle() {
        let mut tilt = Tilt::default();
        assert_eq!(tilt.away_from_rest([0.1, 0.5], 0.03), egui::Vec2::ZERO);
        let tilted = tilt.away_from_rest([0.3, 0.5], 0.03);
        assert!(tilted.x > 0.5 && tilted.y == 0.0);
        for _ in 0..1000 {
            tilt.away_from_rest([0.3, 0.5], 0.03);
        }
        assert!(tilt.away_from_rest([0.3, 0.5], 0.03).length() < 0.01);
    }

    #[test]
    fn four_quarter_turns_are_none() {
        let mut v = [0.2, 0.7];
        for _ in 0..4 {
            v = turned(v, 1);
        }
        assert_eq!(v, [0.2, 0.7]);
        assert_eq!(turned(turned(v, 1), 3), v);
    }
}
