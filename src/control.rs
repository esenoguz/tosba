//! A grant lives only for the current voice and display session.
use crate::{
    screen::Monitor,
    wire::{CONTROL_BATCH, Gesture},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

#[derive(Clone, Default)]
pub struct Permit(Arc<AtomicU8>);
impl Permit {
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire) == 2
    }
    pub fn active(&self) -> bool {
        self.0.load(Ordering::Acquire) == 1
    }
    pub fn activate(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn stop(&self) {
        self.0.store(2, Ordering::Release)
    }
}

#[derive(Default)]
pub struct ViewerState {
    pub name: String,
    pub offered: bool,
    pub accepted: bool,
    pub stop: bool,
    pub last_frame: Option<Instant>,
    pub events: Vec<Gesture>,
}
impl ViewerState {
    pub fn fresh(&self) -> bool {
        self.last_frame
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
    pub fn push(&mut self, event: Gesture) {
        if !self.accepted || self.stop {
            return;
        }
        if let Gesture::Pointer {
            buttons, wheel: 0, ..
        } = event
        {
            if let Some(last @ Gesture::Pointer { .. }) = self.events.last_mut() {
                if matches!(*last,Gesture::Pointer{buttons:b,wheel:0,..} if b==buttons) {
                    *last = event;
                    return;
                }
            }
        }
        if self.events.len() < CONTROL_BATCH {
            self.events.push(event)
        } else {
            self.stop = true
        }
    }
}
pub fn valid_key(v: u8) -> bool {
    matches!(v,8|9|13|16|17|20|32..=40|45..=57|65..=90|96..=122|186..=192|219..=222)
}
fn inject(input: INPUT) -> bool {
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
}
fn mouse(flags: u32, x: i32, y: i32, data: u32) -> bool {
    inject(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: x,
                dy: y,
                mouseData: data,
                dwFlags: flags,
                ..Default::default()
            },
        },
    })
}
fn key(v: u8, down: bool) -> bool {
    let ext = if matches!(v, 33..=40 | 45 | 46) {
        KEYEVENTF_EXTENDEDKEY
    } else {
        0
    };
    inject(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: v as u16,
                dwFlags: ext | if down { 0 } else { KEYEVENTF_KEYUP },
                ..Default::default()
            },
        },
    })
}
fn axis(t: u16, base: i32, len: i32, origin: i32, total: i32) -> i32 {
    let pixel = (base - origin) as i64 + (t as i64 * (len - 1) as i64 + 32767) / 65535;
    ((pixel * 65536 + 32768) / total.max(1) as i64).clamp(0, 65535) as i32
}
pub struct Host {
    pub permit: Permit,
    pub monitor: Monitor,
    keys: Vec<u8>,
    buttons: u8,
}
impl Host {
    pub fn new(permit: Permit, monitor: Monitor) -> Self {
        Self {
            permit,
            monitor,
            keys: vec![],
            buttons: 0,
        }
    }
    fn buttons(&mut self, next: u8) -> bool {
        for (mask, down, up) in [
            (1, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            (2, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            (4, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        ] {
            if (self.buttons ^ next) & mask != 0 {
                if !mouse(if next & mask == 0 { up } else { down }, 0, 0, 0) {
                    return false;
                }
                self.buttons ^= mask;
            }
        }
        true
    }
    pub fn apply(&mut self, batch: &[Gesture]) -> bool {
        if !self.permit.active() || batch.len() > CONTROL_BATCH || self.monitor.check().is_err() {
            return false;
        }
        for &event in batch {
            if !self.permit.active() {
                return false;
            }
            match event {
                Gesture::Key { vk, down } if valid_key(vk) => {
                    if !down && !self.keys.contains(&vk) {
                        continue;
                    }
                    if !key(vk, down) {
                        return false;
                    }
                    if down {
                        if !self.keys.contains(&vk) {
                            self.keys.push(vk)
                        }
                    } else {
                        self.keys.retain(|x| *x != vk)
                    }
                }
                Gesture::Pointer {
                    x,
                    y,
                    buttons,
                    wheel,
                } if buttons < 8 && wheel.unsigned_abs() <= 1200 => {
                    let m = &self.monitor;
                    let metric = |i| unsafe { GetSystemMetrics(i) };
                    let dx = axis(
                        x,
                        m.x,
                        m.width,
                        metric(SM_XVIRTUALSCREEN),
                        metric(SM_CXVIRTUALSCREEN),
                    );
                    let dy = axis(
                        y,
                        m.y,
                        m.height,
                        metric(SM_YVIRTUALSCREEN),
                        metric(SM_CYVIRTUALSCREEN),
                    );
                    if !mouse(
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        dx,
                        dy,
                        0,
                    ) || !self.buttons(buttons)
                    {
                        return false;
                    }
                    if wheel != 0 && !mouse(MOUSEEVENTF_WHEEL, 0, 0, wheel as u32) {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.permit.stop();
        self.buttons(0);
        for vk in self.keys.drain(..).rev() {
            key(vk, false);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consent_is_one_way_and_coordinates_stay_on_display() {
        let p = Permit::default();
        assert!(!p.active());
        assert!(p.activate());
        p.stop();
        assert!(!p.activate());
        assert!(p.stopped());
        assert!(axis(65535, -1920, 1920, -1920, 3840) < 32768);
        assert!(axis(0, 0, 1920, -1920, 3840) >= 32768);
        assert!(!valid_key(VK_F12 as u8) && !valid_key(VK_LWIN as u8));
    }
}
