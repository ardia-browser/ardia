use std::time::Duration;

use serde_json::Value;
use state::TabId;

use super::answered;
use crate::coordinator::AppCoordinator;
use crate::page_world::{PageWorld, evaluate_in_world};

const INSTALL: &str = concat!(
    "(() => {\n",
    include_str!("../../assets/boosts/readable.js"),
    "\n",
    include_str!("../../assets/boosts/runtime.js"),
    "\n})();\n"
);
const WORLD: PageWorld = PageWorld {
    name: "ardia-boosts",
    deadline: Duration::from_secs(15),
    awaits: true,
};

pub(super) fn call_on(origin: Option<&str>, op: &str, args: &[Value]) -> String {
    let args = Value::from(args.to_vec());
    let elsewhere = origin.map_or_else(String::new, |origin| {
        format!(
            "if (location.origin !== {}) return {{ elsewhere: true }};\n",
            Value::from(origin)
        )
    });
    format!(
        "(() => {{\n{elsewhere}if (!globalThis.ardiaBoosts) return {{ missing: true }};\nreturn ardiaBoosts.{op}(...{args});\n}})()"
    )
}

pub(super) fn installing(call: &str) -> String {
    format!("{INSTALL}{call}")
}

impl AppCoordinator {
    pub(super) fn in_boost_world(
        &self,
        tab: &TabId,
        call: String,
        then: impl FnOnce(&AppCoordinator, Option<Value>, Option<i64>) + 'static,
    ) {
        let (Some(engine), Some(engine_tab)) = (self.engine(), self.engine_tab(tab)) else {
            then(self, None, None);
            return;
        };
        let (known, document) = {
            let mut bridge = self.bridge.lock();
            let entry = bridge.boosts.tabs.entry(tab.clone()).or_default();
            let known = entry.world.filter(|(owner, _)| *owner == engine_tab);
            (known.map(|(_, world)| world), entry.document)
        };
        let (me, tab) = (self.weak(), tab.clone());
        self.spawn(async move {
            let engine = engine.as_ref();
            let (mut reply, mut world) =
                evaluate_in_world(engine, engine_tab, known, WORLD, &call).await;
            if answered(reply.as_ref(), "missing") == Some(true) {
                (reply, world) =
                    evaluate_in_world(engine, engine_tab, world, WORLD, &installing(&call)).await;
            }
            let Some(me) = me.upgrade() else {
                return;
            };
            if let Some(entry) = me.bridge.lock().boosts.tabs.get_mut(&tab)
                && entry.document == document
            {
                entry.world = world.map(|world| (engine_tab, world));
            }
            then(&me, reply, world);
        });
    }
}
