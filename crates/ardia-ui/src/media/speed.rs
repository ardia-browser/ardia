use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, TabId};

use crate::media::session::{MediaCommand, NowPlaying, Playback, Session};
use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, MenuItem};

pub const OFFERED: bool = cfg!(target_os = "macos");
pub const SPEEDS: [f64; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];
pub const FASTER: &str = "faster";
pub const SLOWER: &str = "slower";
pub const NORMAL: &str = "normal";
pub const MENU_KEY: &str = "playbackSpeed";
pub const MENU_TITLE: &str = "Playback Speed";
pub const SYMBOL: &str = "gauge.with.needle";
const SLOWEST: f64 = 0.0625;
const FASTEST: f64 = 16.0;
const SAME: f64 = 0.01;

pub fn playback_rate(value: f64) -> Option<f64> {
    (value.is_finite() && (SLOWEST..=FASTEST).contains(&value)).then_some(value)
}

pub fn set_rate(now: &mut NowPlaying, rate: f64, now_ms: f64) -> Option<MediaCommand> {
    let rate = playback_rate(rate)?;
    now.position = now.position_at(now_ms);
    now.timestamp = now_ms;
    now.rate = rate;
    Some(MediaCommand::SetRate(rate))
}

pub fn shown_rate(session: &Session) -> Option<f64> {
    if session.now.playback == Playback::None || !session.now.controllable {
        return None;
    }
    Some(playback_rate(session.now.rate).unwrap_or(1.0))
}

pub fn is_normal(rate: f64) -> bool {
    (rate - 1.0).abs() < SAME
}

pub fn speed_title(rate: f64) -> String {
    if is_normal(rate) {
        return "Normal".to_owned();
    }
    let digits = format!("{rate:.2}");
    format!("{}×", digits.trim_end_matches('0').trim_end_matches('.'))
}

pub fn stepped(rate: f64, step: &str) -> Option<f64> {
    match step {
        FASTER => SPEEDS.iter().copied().find(|speed| *speed > rate + SAME),
        SLOWER => SPEEDS
            .iter()
            .rev()
            .copied()
            .find(|speed| *speed < rate - SAME),
        NORMAL => (!is_normal(rate)).then_some(1.0),
        _ => None,
    }
}

pub fn speed_entries(tab: &Tab, rate: Option<f64>) -> Vec<MenuEntry> {
    let Some(rate) = rate.filter(|_| OFFERED) else {
        return Vec::new();
    };
    let speeds = SPEEDS
        .iter()
        .map(|&speed| {
            let title = speed_title(speed);
            let item = MenuItem::new(format!("speed:{speed}"), title)
                .checked((speed - rate).abs() < SAME)
                .msg(Msg::PlaybackSpeed {
                    tab: tab.id.clone(),
                    rate: speed,
                });
            if is_normal(speed) {
                item.entry()
            } else {
                item.verbatim().entry()
            }
        })
        .collect();
    vec![MenuEntry::submenu(MENU_KEY, MENU_TITLE, None, speeds).symbol(SYMBOL)]
}

pub fn command_tab(state: &BrowserState, window: &str) -> Option<TabId> {
    state
        .shown_peek(window)
        .and_then(|peek| state.tab(peek.tab_id.as_str()))
        .or_else(|| state.active_tab(window))
        .map(|tab| tab.id.clone())
}

pub fn offers_commands(state: &BrowserState, window: &str) -> bool {
    OFFERED
        && command_tab(state, window)
            .and_then(|tab| state.tab(tab.as_str()))
            .is_some_and(|tab| tab.live.audible)
}

pub fn command_msg(tab: TabId, session: Option<&Session>, step: &str) -> Option<Msg> {
    if !OFFERED {
        return None;
    }
    let rate = stepped(shown_rate(session?)?, step)?;
    Some(Msg::PlaybackSpeed { tab, rate })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(rate: f64) -> Session {
        Session {
            now: NowPlaying {
                playback: Playback::Playing,
                controllable: true,
                rate,
                ..NowPlaying::default()
            },
            played_at: 0.0,
        }
    }

    #[test]
    fn speeds_read_as_multipliers_and_one_reads_as_normal() {
        let titles: Vec<String> = SPEEDS.iter().map(|&s| speed_title(s)).collect();
        assert_eq!(
            titles,
            [
                "0.5×", "0.75×", "Normal", "1.25×", "1.5×", "1.75×", "2×", "3×"
            ]
        );
        assert_eq!(speed_title(1.1), "1.1×");
    }

    #[test]
    fn faster_and_slower_step_through_the_offered_speeds_and_stop_at_the_ends() {
        assert_eq!(stepped(1.0, FASTER), Some(1.25));
        assert_eq!(stepped(1.0, SLOWER), Some(0.75));
        assert_eq!(stepped(1.1, FASTER), Some(1.25));
        assert_eq!(stepped(1.1, SLOWER), Some(1.0));
        assert_eq!(stepped(2.0, FASTER), Some(3.0));
        assert_eq!(stepped(3.0, FASTER), None);
        assert_eq!(stepped(0.5, SLOWER), None);
        assert_eq!(stepped(4.0, SLOWER), Some(3.0));
        assert_eq!(stepped(1.5, NORMAL), Some(1.0));
        assert_eq!(stepped(1.0, NORMAL), None);
        assert_eq!(stepped(1.0, "sideways"), None);
    }

    #[test]
    fn a_rate_outside_what_browsers_play_is_refused() {
        assert_eq!(playback_rate(2.0), Some(2.0));
        assert_eq!(playback_rate(0.0), None);
        assert_eq!(playback_rate(17.0), None);
        assert_eq!(playback_rate(f64::NAN), None);
    }

    #[test]
    fn only_controllable_media_offers_a_speed_and_a_paused_rate_reads_as_normal() {
        assert_eq!(shown_rate(&playing(1.5)), Some(1.5));
        assert_eq!(shown_rate(&playing(0.0)), Some(1.0));
        let mut stopped = playing(1.5);
        stopped.now.playback = Playback::None;
        assert_eq!(shown_rate(&stopped), None);
        let mut fixed = playing(1.5);
        fixed.now.controllable = false;
        assert_eq!(shown_rate(&fixed), None);
    }

    #[test]
    fn the_commands_step_from_the_rate_the_page_reports() {
        let tab = TabId::new("t1");
        let expected = OFFERED.then(|| Msg::PlaybackSpeed {
            tab: tab.clone(),
            rate: 1.75,
        });
        assert_eq!(
            command_msg(tab.clone(), Some(&playing(1.5)), FASTER),
            expected
        );
        assert_eq!(command_msg(tab.clone(), None, FASTER), None);
        assert_eq!(command_msg(tab, Some(&playing(3.0)), FASTER), None);
    }
}
