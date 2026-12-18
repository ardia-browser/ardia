use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PAGE_SETTLE_RANGE: (f64, f64) = (0.15, 0.6);
pub const RESPONSE_RANGE: (f64, f64) = (0.08, 0.6);
pub const DAMPING_RANGE: (f64, f64) = (0.8, 1.0);
pub const PEEK_EDGE_ZONE_RANGE: (f64, f64) = (2.0, 12.0);
pub const PEEK_EDGE_OPEN_DELAY_RANGE: (f64, f64) = (0.0, 400.0);
pub const PEEK_EDGE_CLOSE_DELAY_RANGE: (f64, f64) = (0.0, 600.0);
pub const DRAG_EDGE_BAND_RANGE: (f64, f64) = (12.0, 40.0);
pub const DRAG_EDGE_HOLD_RANGE: (f64, f64) = (150.0, 1000.0);
pub const DRAG_EDGE_RESTART_RANGE: (f64, f64) = (0.0, 8.0);
pub const SIDEBAR_SNAP_WIDTH_RANGE: (f64, f64) = (160.0, 400.0);
pub const SIDEBAR_SNAP_ZONE_RANGE: (f64, f64) = (0.0, 16.0);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Map<String, Value>")]
pub struct SpringSpec {
    pub response: f64,
    pub damping: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Map<String, Value>")]
pub struct ChromeMotion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_settle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_show: Option<SpringSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_hide: Option<SpringSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peek_in: Option<SpringSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peek_out: Option<SpringSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peek_edge: Option<PeekEdge>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Map<String, Value>")]
pub struct PeekEdge {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_delay: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_delay: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Map<String, Value>")]
pub struct DragEdgeSwitch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_after: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Map<String, Value>")]
pub struct SidebarSnap {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PeekEdgeFields {
    #[serde(default)]
    zone: Option<f64>,
    #[serde(default)]
    open_delay: Option<f64>,
    #[serde(default)]
    close_delay: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DragEdgeFields {
    #[serde(default)]
    band: Option<f64>,
    #[serde(default)]
    hold: Option<f64>,
    #[serde(default)]
    restart_after: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapFields {
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    zone: Option<f64>,
}

impl TryFrom<Map<String, Value>> for PeekEdge {
    type Error = serde_json::Error;

    fn try_from(fields: Map<String, Value>) -> Result<Self, Self::Error> {
        let PeekEdgeFields {
            zone,
            open_delay,
            close_delay,
        } = serde_json::from_value(Value::Object(fields))?;
        Ok(PeekEdge {
            zone,
            open_delay,
            close_delay,
        })
    }
}

impl TryFrom<Map<String, Value>> for DragEdgeSwitch {
    type Error = serde_json::Error;

    fn try_from(fields: Map<String, Value>) -> Result<Self, Self::Error> {
        let DragEdgeFields {
            band,
            hold,
            restart_after,
        } = serde_json::from_value(Value::Object(fields))?;
        Ok(DragEdgeSwitch {
            band,
            hold,
            restart_after,
        })
    }
}

impl TryFrom<Map<String, Value>> for SidebarSnap {
    type Error = serde_json::Error;

    fn try_from(fields: Map<String, Value>) -> Result<Self, Self::Error> {
        let SnapFields { width, zone } = serde_json::from_value(Value::Object(fields))?;
        Ok(SidebarSnap { width, zone })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpringFields {
    response: f64,
    damping: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MotionFields {
    #[serde(default)]
    page_settle: Option<f64>,
    #[serde(default)]
    sidebar_show: Option<SpringSpec>,
    #[serde(default)]
    sidebar_hide: Option<SpringSpec>,
    #[serde(default)]
    peek_in: Option<SpringSpec>,
    #[serde(default)]
    peek_out: Option<SpringSpec>,
    #[serde(default)]
    peek_edge: Option<PeekEdge>,
}

impl TryFrom<Map<String, Value>> for SpringSpec {
    type Error = serde_json::Error;

    fn try_from(fields: Map<String, Value>) -> Result<Self, Self::Error> {
        let SpringFields { response, damping } = serde_json::from_value(Value::Object(fields))?;
        Ok(SpringSpec { response, damping })
    }
}

impl TryFrom<Map<String, Value>> for ChromeMotion {
    type Error = serde_json::Error;

    fn try_from(fields: Map<String, Value>) -> Result<Self, Self::Error> {
        let MotionFields {
            page_settle,
            sidebar_show,
            sidebar_hide,
            peek_in,
            peek_out,
            peek_edge,
        } = serde_json::from_value(Value::Object(fields))?;
        Ok(ChromeMotion {
            page_settle,
            sidebar_show,
            sidebar_hide,
            peek_in,
            peek_out,
            peek_edge,
        })
    }
}

impl ChromeMotion {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn springs(&self) -> [Option<SpringSpec>; 4] {
        [
            self.sidebar_show,
            self.sidebar_hide,
            self.peek_in,
            self.peek_out,
        ]
    }
}

fn within(value: f64, (min, max): (f64, f64)) -> bool {
    value.is_finite() && (min..=max).contains(&value)
}

impl SpringSpec {
    pub fn valid(&self) -> bool {
        within(self.response, RESPONSE_RANGE) && within(self.damping, DAMPING_RANGE)
    }
}

fn within_if_set(value: Option<f64>, range: (f64, f64)) -> bool {
    value.is_none_or(|value| within(value, range))
}

impl PeekEdge {
    pub fn valid(&self) -> bool {
        within_if_set(self.zone, PEEK_EDGE_ZONE_RANGE)
            && within_if_set(self.open_delay, PEEK_EDGE_OPEN_DELAY_RANGE)
            && within_if_set(self.close_delay, PEEK_EDGE_CLOSE_DELAY_RANGE)
    }
}

impl DragEdgeSwitch {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl SidebarSnap {
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }

    pub fn target(&self) -> Option<(f64, f64)> {
        self.width.zip(self.zone)
    }
}

pub fn valid(motion: &ChromeMotion) -> bool {
    motion
        .page_settle
        .is_none_or(|settle| within(settle, PAGE_SETTLE_RANGE))
        && motion.springs().iter().flatten().all(SpringSpec::valid)
        && motion.peek_edge.as_ref().is_none_or(PeekEdge::valid)
}

pub fn valid_drag_edge_switch(switch: &DragEdgeSwitch) -> bool {
    within_if_set(switch.band, DRAG_EDGE_BAND_RANGE)
        && within_if_set(switch.hold, DRAG_EDGE_HOLD_RANGE)
        && within_if_set(switch.restart_after, DRAG_EDGE_RESTART_RANGE)
}

pub fn valid_sidebar_snap(snap: &SidebarSnap) -> bool {
    snap.is_off()
        || snap.target().is_some_and(|(width, zone)| {
            within(width, SIDEBAR_SNAP_WIDTH_RANGE) && within(zone, SIDEBAR_SNAP_ZONE_RANGE)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parsed(value: Value) -> Option<ChromeMotion> {
        serde_json::from_value::<ChromeMotion>(value)
            .ok()
            .filter(valid)
    }

    fn spring(response: f64, damping: f64) -> Option<SpringSpec> {
        Some(SpringSpec { response, damping })
    }

    #[test]
    fn an_empty_object_is_the_default_and_round_trips() {
        assert_eq!(parsed(json!({})), Some(ChromeMotion::default()));
        assert_eq!(
            serde_json::to_value(ChromeMotion::default()).ok(),
            Some(json!({}))
        );
        assert!(ChromeMotion::default().is_empty());
    }

    #[test]
    fn every_key_parses_at_its_bounds() {
        let motion = parsed(json!({
            "pageSettle": 0.15,
            "sidebarShow": {"response": 0.08, "damping": 0.8},
            "sidebarHide": {"response": 0.6, "damping": 1.0},
            "peekIn": {"response": 0.3, "damping": 0.95},
            "peekOut": {"response": 0.2, "damping": 1}
        }));
        assert_eq!(
            motion,
            Some(ChromeMotion {
                page_settle: Some(0.15),
                sidebar_show: spring(0.08, 0.8),
                sidebar_hide: spring(0.6, 1.0),
                peek_in: spring(0.3, 0.95),
                peek_out: spring(0.2, 1.0),
                peek_edge: None,
            })
        );
    }

    #[test]
    fn a_full_value_round_trips_through_json() {
        let motion = ChromeMotion {
            page_settle: Some(0.4),
            peek_in: spring(0.25, 1.0),
            ..ChromeMotion::default()
        };
        let text = serde_json::to_value(motion).ok();
        assert_eq!(
            text,
            Some(json!({"pageSettle": 0.4, "peekIn": {"response": 0.25, "damping": 1.0}}))
        );
        assert_eq!(text.and_then(parsed), Some(motion));
    }

    #[test]
    fn values_outside_the_bounds_are_refused() {
        for bad in [
            json!({"pageSettle": 0.149}),
            json!({"pageSettle": 0.61}),
            json!({"pageSettle": -1}),
            json!({"sidebarShow": {"response": 0.07, "damping": 1}}),
            json!({"sidebarHide": {"response": 0.61, "damping": 1}}),
            json!({"peekIn": {"response": 0.2, "damping": 0.79}}),
            json!({"peekOut": {"response": 0.2, "damping": 1.01}}),
        ] {
            assert_eq!(parsed(bad.clone()), None, "{bad}");
        }
    }

    #[test]
    fn non_finite_values_are_refused() {
        let motion = ChromeMotion {
            page_settle: Some(f64::NAN),
            ..ChromeMotion::default()
        };
        assert!(!valid(&motion));
        let motion = ChromeMotion {
            peek_in: spring(f64::INFINITY, 1.0),
            ..ChromeMotion::default()
        };
        assert!(!valid(&motion));
    }

    #[test]
    fn unknown_keys_and_wrong_types_are_refused() {
        for bad in [
            json!({"bounce": 1}),
            json!({"peekIn": {"response": 0.2, "damping": 1, "mass": 1}}),
            json!({"peekIn": {"response": 0.2}}),
            json!({"pageSettle": "0.4"}),
            json!({"peekIn": 0.3}),
            json!([]),
            json!([0.3, 1.0]),
            json!({"peekIn": [0.3, 1.0]}),
            json!(null),
        ] {
            assert_eq!(parsed(bad.clone()), None, "{bad}");
        }
    }

    fn edge(zone: Option<f64>, open_delay: Option<f64>, close_delay: Option<f64>) -> PeekEdge {
        PeekEdge {
            zone,
            open_delay,
            close_delay,
        }
    }

    #[test]
    fn a_damping_of_point_eight_is_the_new_floor() {
        assert!(
            SpringSpec {
                response: 0.2,
                damping: 0.8
            }
            .valid()
        );
        assert!(
            !SpringSpec {
                response: 0.2,
                damping: 0.799
            }
            .valid()
        );
    }

    #[test]
    fn peek_edge_parses_each_key_at_its_bounds() {
        let motion = parsed(json!({"peekEdge": {"zone": 2, "openDelay": 0, "closeDelay": 600}}));
        assert_eq!(
            motion.and_then(|m| m.peek_edge),
            Some(edge(Some(2.0), Some(0.0), Some(600.0)))
        );
        let top = parsed(json!({"peekEdge": {"zone": 12, "openDelay": 400}}));
        assert_eq!(
            top.and_then(|m| m.peek_edge),
            Some(edge(Some(12.0), Some(400.0), None))
        );
        assert_eq!(
            parsed(json!({"peekEdge": {}})).and_then(|m| m.peek_edge),
            Some(PeekEdge::default())
        );
    }

    #[test]
    fn peek_edge_refuses_values_outside_its_bounds_and_unknown_keys() {
        for bad in [
            json!({"peekEdge": {"zone": 1.9}}),
            json!({"peekEdge": {"zone": 12.5}}),
            json!({"peekEdge": {"openDelay": -1}}),
            json!({"peekEdge": {"openDelay": 401}}),
            json!({"peekEdge": {"closeDelay": 601}}),
            json!({"peekEdge": {"hold": 100}}),
            json!({"peekEdge": [8, 100, 300]}),
            json!({"peekEdge": {"zone": "8"}}),
        ] {
            assert_eq!(parsed(bad.clone()), None, "{bad}");
        }
    }

    #[test]
    fn peek_edge_round_trips_and_leaves_motion_unset_without_it() {
        let motion = ChromeMotion {
            peek_edge: Some(edge(Some(8.0), Some(100.0), Some(300.0))),
            ..ChromeMotion::default()
        };
        let value = serde_json::to_value(motion).ok();
        assert_eq!(
            value,
            Some(json!({"peekEdge": {"zone": 8.0, "openDelay": 100.0, "closeDelay": 300.0}}))
        );
        assert_eq!(value.and_then(parsed), Some(motion));
        assert_eq!(ChromeMotion::default().peek_edge, None);
    }

    fn drag(value: Value) -> Option<DragEdgeSwitch> {
        serde_json::from_value::<DragEdgeSwitch>(value)
            .ok()
            .filter(valid_drag_edge_switch)
    }

    #[test]
    fn drag_edge_switch_defaults_to_empty_and_reads_its_bounds() {
        assert_eq!(drag(json!({})), Some(DragEdgeSwitch::default()));
        assert!(DragEdgeSwitch::default().is_empty());
        assert_eq!(
            serde_json::to_value(DragEdgeSwitch::default()).ok(),
            Some(json!({}))
        );
        assert_eq!(
            drag(json!({"band": 12, "hold": 1000, "restartAfter": 0})),
            Some(DragEdgeSwitch {
                band: Some(12.0),
                hold: Some(1000.0),
                restart_after: Some(0.0),
            })
        );
        assert_eq!(
            drag(json!({"band": 40, "hold": 150, "restartAfter": 8})).map(|d| d.restart_after),
            Some(Some(8.0))
        );
    }

    #[test]
    fn drag_edge_switch_refuses_bad_values() {
        for bad in [
            json!({"band": 11}),
            json!({"band": 41}),
            json!({"hold": 149}),
            json!({"hold": 1001}),
            json!({"restartAfter": -0.5}),
            json!({"restartAfter": 9}),
            json!({"zone": 20}),
            json!([20, 500, 3]),
            json!(null),
        ] {
            assert_eq!(drag(bad.clone()), None, "{bad}");
        }
        assert!(!valid_drag_edge_switch(&DragEdgeSwitch {
            hold: Some(f64::NAN),
            ..DragEdgeSwitch::default()
        }));
    }

    fn snap(value: Value) -> Option<SidebarSnap> {
        serde_json::from_value::<SidebarSnap>(value)
            .ok()
            .filter(valid_sidebar_snap)
    }

    #[test]
    fn sidebar_snap_is_off_when_empty_and_needs_both_keys_otherwise() {
        assert_eq!(snap(json!({})), Some(SidebarSnap::default()));
        assert!(SidebarSnap::default().is_off());
        assert_eq!(SidebarSnap::default().target(), None);
        let on = snap(json!({"width": 228, "zone": 8}));
        assert_eq!(on.and_then(|s| s.target()), Some((228.0, 8.0)));
        assert_eq!(
            snap(json!({"width": 160, "zone": 0})).and_then(|s| s.target()),
            Some((160.0, 0.0))
        );
        assert_eq!(
            snap(json!({"width": 400, "zone": 16})).and_then(|s| s.target()),
            Some((400.0, 16.0))
        );
    }

    #[test]
    fn sidebar_snap_refuses_bad_values() {
        for bad in [
            json!({"width": 228}),
            json!({"zone": 8}),
            json!({"width": 159, "zone": 8}),
            json!({"width": 401, "zone": 8}),
            json!({"width": 228, "zone": 17}),
            json!({"width": 228, "zone": -1}),
            json!({"width": 228, "zone": 8, "speed": 1}),
            json!([228, 8]),
        ] {
            assert_eq!(snap(bad.clone()), None, "{bad}");
        }
    }
}
