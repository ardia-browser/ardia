use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

fn elapsed(now: u32, last: u32) -> f64 {
    f64::from(now.wrapping_sub(last)) / 1000.0
}

pub fn seconds_since_input() -> f64 {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return 0.0;
    }
    elapsed(unsafe { GetTickCount() }, info.dwTime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_time_survives_the_windows_tick_counter_wrapping() {
        for last in [0, 1000, u32::MAX - 500, u32::MAX] {
            for ticks in [0, 1, 999, 1000, 60000] {
                assert_eq!(
                    elapsed(last.wrapping_add(ticks), last),
                    f64::from(ticks) / 1000.
                );
            }
        }
    }
}
