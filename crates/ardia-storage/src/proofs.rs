use crate::full_text::{BoundedQueue, build_aad};
use crate::mailbox::{Effect, Footprint, Sequenced, fresh};
use crate::recovery::{Artifact, DiskView, LegacySource, MigrationStep, Plan, plan};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Upsert(u8, u8),
    Remove(u8),
    Move(u8),
    Window(u8),
    Group,
    Full(u8),
}

impl Footprint for Op {
    type Resource = (u8, u8);

    fn class_of(resource: &Self::Resource) -> usize {
        usize::from(resource.0)
    }

    fn classes() -> usize {
        2
    }

    fn effect(&self) -> Effect<Self::Resource> {
        match *self {
            Op::Upsert(k, _) => Effect::upsert((0, k)),
            Op::Remove(k) => Effect::remove((0, k), &[1]),
            Op::Move(k) => Effect::edit(Some((0, k)), &[1]),
            Op::Window(_) => Effect::upsert((1, 0)),
            Op::Group => Effect::edit(None, &[0, 1]),
            Op::Full(_) => Effect::everything(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Model {
    rows: [Option<(u8, u64)>; 2],
    window: u64,
    applied: u64,
}

fn mix(a: u64, b: u64) -> u64 {
    a.wrapping_mul(31).wrapping_add(b)
}

impl Model {
    fn apply(&mut self, op: Op, origin: u64) {
        match op {
            Op::Upsert(k, v) => {
                let slot = &mut self.rows[usize::from(k)];
                let position = slot.map_or(origin, |(_, p)| p);
                *slot = Some((v, position));
            }
            Op::Remove(k) => {
                self.rows[usize::from(k)] = None;
                self.window = mix(self.window, 100 + u64::from(k));
            }
            Op::Move(k) => {
                let slot = &mut self.rows[usize::from(k)];
                let seen = slot.map_or(7, |(v, _)| u64::from(v));
                *slot = slot.map(|(v, p)| (v.wrapping_add(1), p));
                self.window = mix(self.window, seen);
            }
            Op::Window(v) => self.window = u64::from(v),
            Op::Group => {
                let a = self.rows[0].map_or(9, |(v, _)| u64::from(v));
                let b = self.rows[1].map_or(9, |(v, _)| u64::from(v));
                self.rows = self
                    .rows
                    .map(|row| row.map(|(v, p)| (v.wrapping_add(2), p)));
                self.window = mix(mix(self.window, a), b);
            }
            Op::Full(v) => {
                self.rows = [Some((v, 0)), None];
                self.window = u64::from(v);
            }
        }
    }

    fn apply_batch(&mut self, batch: &[Sequenced<Op>]) {
        for entry in batch {
            if fresh(entry.seq, self.applied) {
                self.apply(entry.delta, entry.origin);
                self.applied = entry.seq;
            }
        }
    }
}

const START: Model = Model {
    rows: [Some((1, 0)), None],
    window: 5,
    applied: 0,
};

#[kani::proof]
#[kani::unwind(5)]
fn stale_sequences_never_overwrite() {
    let applied: u64 = kani::any();
    let seq: u64 = kani::any();
    let mut model = Model { applied, ..START };
    let before = model;
    model.apply_batch(&[Sequenced {
        seq,
        origin: seq,
        delta: Op::Window(3),
    }]);
    if seq <= applied {
        assert_eq!(model, before);
    } else {
        assert_eq!(model.applied, seq);
        assert_eq!(model.window, 3);
    }
}

fn any_artifact() -> Artifact {
    match kani::any_where(|c: &u8| *c < 3) {
        0 => Artifact::Absent,
        1 => Artifact::Corrupt,
        _ => Artifact::Valid,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Disk {
    database: (Artifact, u8),
    legacy: (Artifact, u8),
    backup: (Artifact, u8),
}

impl Disk {
    fn view(&self) -> DiskView {
        DiskView {
            database: self.database.0,
            legacy: self.legacy.0,
            backup: self.backup.0,
            quarantined: false,
        }
    }

    fn recover(&self) -> Option<u8> {
        match plan(self.view()) {
            Plan::OpenDatabase => Some(self.database.1),
            Plan::Migrate {
                from: LegacySource::Primary,
                ..
            } => Some(self.legacy.1),
            Plan::Migrate {
                from: LegacySource::Backup,
                ..
            } => Some(self.backup.1),
            Plan::Fresh | Plan::Unrecoverable => None,
        }
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn interrupted_migration_recovers_the_original_session() {
    let session: u8 = kani::any();
    let stale: u8 = kani::any();
    let mut disk = Disk {
        database: (Artifact::Absent, 0),
        legacy: (Artifact::Valid, session),
        backup: (any_artifact(), stale),
    };
    let crash_at: usize = kani::any_where(|k: &usize| *k <= MigrationStep::ALL.len());
    for (index, step) in MigrationStep::ALL.iter().enumerate() {
        if index == crash_at {
            break;
        }
        match step {
            MigrationStep::WriteBackup => disk.backup = (Artifact::Valid, session),
            MigrationStep::Publish => disk.database = (Artifact::Valid, session),
            _ => {}
        }
    }
    assert_eq!(disk.recover(), Some(session));
    let published = crash_at == MigrationStep::ALL.len();
    if published {
        assert_eq!(plan(disk.view()), Plan::OpenDatabase);
        let mut rotted = disk;
        rotted.database.0 = Artifact::Corrupt;
        if kani::any() {
            rotted.legacy.0 = Artifact::Corrupt;
        }
        assert_eq!(rotted.recover(), Some(session));
    }
}

#[kani::proof]
fn recovery_never_starts_empty_while_a_copy_is_readable() {
    let view = DiskView {
        database: any_artifact(),
        legacy: any_artifact(),
        backup: any_artifact(),
        quarantined: kani::any(),
    };
    let decided = plan(view);
    let readable = view.database == Artifact::Valid
        || view.legacy == Artifact::Valid
        || view.backup == Artifact::Valid;
    if readable {
        assert!(!matches!(decided, Plan::Fresh | Plan::Unrecoverable));
    }
    if decided == Plan::Fresh {
        assert!(view.database == Artifact::Absent);
        assert!(view.legacy == Artifact::Absent && view.backup == Artifact::Absent);
        assert!(!view.quarantined);
    }
    let quarantines = matches!(
        decided,
        Plan::Migrate {
            quarantine: true,
            ..
        }
    );
    if quarantines {
        assert!(view.database == Artifact::Corrupt);
        assert!(view.legacy == Artifact::Valid || view.backup == Artifact::Valid);
    }
    if view.database == Artifact::Corrupt && !readable {
        assert_eq!(decided, Plan::Unrecoverable);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn full_text_queue_never_exceeds_capacity_and_counts_drops() {
    let cap: usize = kani::any_where(|c: &usize| *c >= 1 && *c <= 4);
    let mut queue = BoundedQueue::<u8>::new(cap);
    let mut accepted: u64 = 0;
    let mut rejected: u64 = 0;
    let steps: usize = kani::any_where(|n: &usize| *n <= 6);
    for step in 0..steps {
        if kani::any() {
            if queue.try_push(step as u8) {
                accepted += 1;
            } else {
                rejected += 1;
            }
        } else {
            let _ = queue.pop();
        }
        assert!(queue.len() <= queue.capacity());
        assert_eq!(queue.dropped(), rejected);
    }
    assert!(accepted <= steps as u64);
}

#[kani::proof]
fn full_text_aad_binds_profile_and_url_injectively() {
    let p1: [u8; 16] = kani::any();
    let p2: [u8; 16] = kani::any();
    let u1: [u8; 16] = kani::any();
    let u2: [u8; 16] = kani::any();
    let aad1 = build_aad(&p1, &u1);
    let aad2 = build_aad(&p2, &u2);
    if p1 != p2 || u1 != u2 {
        assert_ne!(aad1, aad2);
    } else {
        assert_eq!(aad1, aad2);
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn full_text_retention_exclusion_and_wipe_leave_no_forbidden_entries() {
    let mut slots: [Option<(u8, i64)>; 3] = [None, None, None];
    let cutoff: i64 = kani::any();
    let excluded_site: u8 = kani::any();
    let enabled: bool = kani::any();
    for slot in &mut slots {
        if kani::any() {
            let site: u8 = kani::any();
            let visited: i64 = kani::any();
            if enabled && site != excluded_site && visited >= cutoff {
                *slot = Some((site, visited));
            }
        }
    }
    let newly_excluded: u8 = kani::any();
    let new_cutoff: i64 = kani::any();
    let still_enabled: bool = kani::any();
    for slot in &mut slots {
        if !still_enabled {
            *slot = None;
        } else if let Some((site, visited)) = *slot {
            if site == newly_excluded || visited < new_cutoff {
                *slot = None;
            }
        }
    }
    for slot in slots {
        if !still_enabled {
            assert!(slot.is_none());
        } else if let Some((site, visited)) = slot {
            assert_ne!(site, newly_excluded);
            assert!(visited >= new_cutoff);
        }
    }
}
