use super::*;
use std::collections::BTreeMap;

pub type Rules = BTreeMap<String, ProfileAccess>;
pub type Agents = BTreeMap<String, Rules>;
const MAX_AGENTS: usize = 16;

pub(crate) fn agent_parts(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix("agent:")?.split_once(':')
}

impl StoredApproval {
    fn for_agent(&self, id: &str, rules: &Rules) -> Self {
        Self {
            key: format!("agent:{id}:{}", self.key),
            name: format!(
                "Agent {} · {}",
                id.chars().take(16).collect::<String>(),
                self.name
            ),
            signed_by: format!("Public key {id}"),
            path: self.path.clone(),
            added: self.added,
            until: self.until,
            access: Access::Profiles(rules.clone()),
        }
    }

    pub(super) fn settings_rows(&self) -> Vec<Value> {
        let mut rows = vec![self.wire()];
        if let Access::Agents(agents) = &self.access {
            rows[0]["access"] = json!({"agents":true});
            rows.extend(
                agents
                    .iter()
                    .map(|(id, rules)| self.for_agent(id, rules).wire()),
            );
        }
        rows
    }
}

pub(crate) fn bind_agent(
    dir: &Path,
    parent: &str,
    id: &str,
    now: f64,
) -> Option<(StoredApproval, bool)> {
    let mut loaded = load(dir, now);
    if loaded.problem.is_some() {
        return None;
    }
    let approval = loaded.entries.iter_mut().find(|a| a.key == parent)?;
    let Access::Agents(agents) = &mut approval.access else {
        return None;
    };
    let new = !agents.contains_key(id);
    if new && agents.len() >= MAX_AGENTS {
        return None;
    }
    let rules = agents.entry(id.to_owned()).or_default().clone();
    let child = approval.for_agent(id, &rules);
    if new {
        save(dir, &loaded.entries).ok()?;
    }
    Some((child, new))
}

pub(super) fn edit(
    entry: &mut StoredApproval,
    agent: Option<&str>,
    data: Option<&str>,
    rule: &str,
) -> Result<StoredApproval, String> {
    let invalid = "Invalid profile permission";
    let Some(data) = data else {
        if agent.is_some() {
            return Err(invalid.into());
        }
        entry.access = match (&entry.access, rule) {
            (Access::Full, "limit") => Access::Profiles(Default::default()),
            (Access::Full | Access::Profiles(_), "agents") => Access::Agents(Default::default()),
            _ => return Err(invalid.into()),
        };
        return Ok(entry.clone());
    };
    let rules = match (&mut entry.access, agent) {
        (Access::Profiles(rules), None) => rules,
        (Access::Agents(agents), Some(id)) => agents.get_mut(id).ok_or(invalid)?,
        _ => return Err(invalid.into()),
    };
    match rule {
        "deny" => {
            rules.remove(data);
        }
        "ask" | "always" => {
            rules.insert(
                data.to_owned(),
                if rule == "ask" {
                    ProfileAccess::Ask
                } else {
                    ProfileAccess::Always
                },
            );
        }
        _ => return Err(invalid.into()),
    }
    if let Some(id) = agent {
        let rules = rules.clone();
        Ok(entry.for_agent(id, &rules))
    } else {
        Ok(entry.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_peer::ControlPeer;

    #[test]
    fn enrollment_is_bounded_and_never_inherits_or_evicts_access() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for parent in ["one", "two"] {
            add(
                root,
                ControlPeer::unknown(42).approval(parent, 1.0, None),
                1.0,
            )
            .unwrap();
            assert!(bind_agent(root, parent, "first", 1.0).is_none());
            set_access(root, parent, None, "limit", 1.0).unwrap();
            set_access(root, parent, Some("Default"), "always", 1.0).unwrap();
            set_access(root, parent, None, "agents", 1.0).unwrap();
            let (child, new) = bind_agent(root, parent, "first", 1.0).unwrap();
            assert!(new);
            assert_eq!(child.access, Access::Profiles(Default::default()));
            assert!(set_access(root, parent, Some("Default"), "always", 1.0).is_err());
        }
        set_access(root, "agent:first:one", Some("Default"), "ask", 1.0).unwrap();
        for index in 1..MAX_AGENTS {
            assert!(bind_agent(root, "one", &index.to_string(), 1.0).unwrap().1);
        }
        assert!(bind_agent(root, "one", "overflow", 1.0).is_none());
        let (first, new) = bind_agent(root, "one", "first", 1.0).unwrap();
        assert!(!new && first.asks_for("Default"));
        assert!(
            !bind_agent(root, "two", "first", 1.0)
                .unwrap()
                .0
                .asks_for("Default")
        );
        assert!(revoke(root, "agent:first:one", 1.0).unwrap());
        assert!(bind_agent(root, "one", "overflow", 1.0).unwrap().1);
        assert!(!bind_agent(root, "two", "first", 1.0).unwrap().1);
    }
}
